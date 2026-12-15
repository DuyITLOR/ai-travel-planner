//! Contract tests for `/itineraries`, following docs/contract/itineraries.md. Section numbers
//! in the test names point at that file. Itineraries live in `InMemoryItineraryStore`, place
//! data in `InMemoryPlaceStore` and tokens are checked against a fixed secret: these tests
//! reach no network.

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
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
    problem::{ProblemType, TYPE_BASE},
    weather::{
        source::{FixedWeatherSource, SourceError},
        system_clock,
    },
};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode},
};
use chrono::NaiveDate;
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "itineraries-contract-test-secret-not-a-real-one";

const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const MINH: Uuid = Uuid::from_u128(0x0b7e_1d2c_1111_4222_8333_9444_5555_6666);
/// A valid token whose account has no `profiles` row.
const NO_PROFILE: Uuid = Uuid::from_u128(0x99);
const LINH_CHAT: Uuid = Uuid::from_u128(0xc0de_0000_0000_4000_8000_0000_0000_0001);
const MINH_CHAT: Uuid = Uuid::from_u128(0xc0de_0000_0000_4000_8000_0000_0000_0002);

/// Open 08:00–22:00 every day.
fn place(id: &str, name: &str) -> Place {
    let hours: HashMap<String, Vec<Vec<String>>> =
        ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
            .into_iter()
            .map(|d| (d.to_string(), vec![vec!["08:00".into(), "22:00".into()]]))
            .collect();
    Place {
        id: id.into(),
        name: name.into(),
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

fn item(place: &str, id: &str, name: &str, price: i64) -> MenuItem {
    MenuItem {
        item_id: id.into(),
        place_id: place.into(),
        name: name.into(),
        kind: "drink".into(),
        price_vnd: price,
    }
}

/// Two places 20 minutes apart.
fn places() -> InMemoryPlaceStore {
    let travel = |a: &str, b: &str, minutes| TravelTime {
        from_place_id: a.into(),
        to_place_id: b.into(),
        minutes,
    };
    InMemoryPlaceStore {
        places: vec![place("p001", "Quán Một"), place("p002", "Quán Hai")],
        menu: vec![
            item("p001", "p001-a", "Cà phê sữa", 30_000),
            item("p002", "p002-a", "Trà đào", 45_000),
        ],
        travel: vec![
            travel("p001", "p001", 0),
            travel("p002", "p002", 0),
            travel("p001", "p002", 20),
            travel("p002", "p001", 20),
        ],
        unavailable: false,
    }
}

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

fn app_with(store: Arc<InMemoryItineraryStore>) -> Router {
    let state = AppState::new(Db::disabled())
        .with_itineraries(store)
        .with_places(Arc::new(places()))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    build_app(&config(), state)
}

fn store() -> Arc<InMemoryItineraryStore> {
    let store = InMemoryItineraryStore::default();
    store.insert_account(LINH);
    store.insert_account(MINH);
    store.insert_conversation(LINH, LINH_CHAT);
    store.insert_conversation(MINH, MINH_CHAT);
    Arc::new(store)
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

fn request() -> Value {
    // 2026-12-12 is a Saturday.
    json!({ "day": "2026-12-12", "start": "08:00", "end": "21:00", "people": 2,
            "budgetPerPersonVnd": 500000, "interests": ["cafe"] })
}

/// A valid ItineraryInput (section 3.2): two stops, 30 minutes between them for 20 of travel.
fn example() -> Value {
    json!({
        "title": "  Thứ Bảy cà phê  ",
        "source": "manual",
        "origin": "227 Nguyễn Văn Cừ, Quận 5",
        "request": request(),
        "stops": [
            { "placeId": "p002", "start": "10:30", "end": "11:30",
              "items": [{ "itemId": "p002-a", "quantity": 1 }], "note": "Ngồi tầng 2" },
            { "placeId": "p001", "start": "09:00", "end": "10:00",
              "items": [{ "itemId": "p001-a", "quantity": 2 }] },
        ],
    })
}

/// As `example`, but the second stop starts 5 minutes after the first ends: `travel-too-long`.
fn rushed() -> Value {
    let mut body = example();
    body["stops"][0]["start"] = json!("10:05");
    body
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

async fn create(app: &Router, user: Uuid, body: Value) -> Res {
    send(app, Method::POST, "/itineraries", user, Some(body)).await
}

/// Creates `example()` for `user` and returns its id.
async fn saved(app: &Router, user: Uuid) -> String {
    let res = create(app, user, example()).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    res.json["id"].as_str().unwrap().to_string()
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
            "/../../docs/contract/itineraries.md"
        );
        let doc = std::fs::read_to_string(path).expect("docs/contract/itineraries.md exists");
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

fn rules(body: &Value) -> Vec<String> {
    body["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["rule"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn s2_problem_table_matches_the_code() {
    let mut in_doc: Vec<(String, u16, String)> = contract_table()
        .iter()
        .map(|r| (r.slug.clone(), r.status, r.title.clone()))
        .collect();
    let mut in_code: Vec<(String, u16, String)> = ProblemType::ITINERARIES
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
    let id = saved(&app, LINH).await;
    let one = format!("/itineraries/{id}");
    let calls = [
        (Method::POST, "/itineraries/check"),
        (Method::POST, "/itineraries"),
        (Method::GET, "/itineraries"),
        (Method::GET, one.as_str()),
        (Method::PUT, one.as_str()),
        (Method::DELETE, one.as_str()),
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
            let res = send_raw(&app, b.body(Body::from(example().to_string())).unwrap()).await;
            assert_problem(&res, ProblemType::Unauthenticated);
            assert_eq!(res.headers["www-authenticate"], "Bearer");
        }
    }
    // Nothing was added or removed by the refused requests.
    assert_eq!(store.len(), 1);
}

#[tokio::test]
async fn s2_405_names_the_allowed_methods() {
    let app = app();
    let id = saved(&app, LINH).await;
    let one = format!("/itineraries/{id}");
    for (method, path, allow) in [
        (Method::GET, "/itineraries/check", "POST"),
        (Method::DELETE, "/itineraries", "GET, HEAD, POST"),
        (Method::POST, one.as_str(), "GET, HEAD, PUT, DELETE"),
    ] {
        let res = send(&app, method, path, LINH, None).await;
        assert_problem(&res, ProblemType::MethodNotAllowed);
        assert_eq!(res.headers["allow"], allow);
    }
}

#[tokio::test]
async fn s2_body_checks_run_in_order_content_type_size_json_fields() {
    let app = app();
    let post = |content_type: Option<&str>, body: String| {
        let mut b = Request::post("/itineraries")
            .header("authorization", format!("Bearer {}", token(LINH)));
        if let Some(ct) = content_type {
            b = b.header("content-type", ct);
        }
        b.body(Body::from(body)).unwrap()
    };
    // 3. Content-Type comes before the size and the JSON.
    let res = send_raw(&app, post(None, "x".repeat(20_000))).await;
    assert_problem(&res, ProblemType::UnsupportedMediaType);
    let res = send_raw(&app, post(Some("text/plain"), "{".into())).await;
    assert_problem(&res, ProblemType::UnsupportedMediaType);
    // 4. Size comes before the JSON.
    let res = send_raw(&app, post(Some("application/json"), "x".repeat(20_000))).await;
    assert_problem(&res, ProblemType::BodyTooLarge);
    // 5. JSON comes before the fields.
    let res = send_raw(&app, post(Some("application/json"), "{".into())).await;
    assert_problem(&res, ProblemType::InvalidJson);
    let res = send_raw(
        &app,
        post(Some("Application/JSON; charset=utf-8"), "[]".into()),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), [""]);
}

// ---------- section 3.2: the input ----------

#[tokio::test]
async fn s3_2_every_broken_field_is_reported_with_its_pointer() {
    let store = store();
    let app = app_with(store.clone());
    let body = json!({
        "title": "   ",
        "source": "imported",
        "conversationId": "not-a-uuid",
        "origin": "x".repeat(121),
        "request": { "day": "2026-02-31", "start": "08:00", "end": "07:00", "people": 0,
                     "budgetPerPersonVnd": 1.5 },
        "stops": [
            { "placeId": "q001", "start": "9h", "end": "10:00", "note": "n".repeat(201) },
            { "placeId": "p001", "start": "12:00", "end": "11:00",
              "items": [{ "itemId": "", "quantity": 21 }] },
        ],
    });
    let res = create(&app, LINH, body).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(
        pointers(&res),
        [
            "/title",
            "/source",
            "/conversationId",
            "/origin",
            "/request/day",
            "/request/end",
            "/request/people",
            "/request/budgetPerPersonVnd",
            "/stops/0/placeId",
            "/stops/0/start",
            "/stops/0/note",
            "/stops/1/end",
            "/stops/1/items/0/itemId",
            "/stops/1/items/0/quantity",
        ]
    );
    assert!(store.is_empty());
}

#[tokio::test]
async fn s3_2_a_save_needs_one_to_twelve_stops_but_a_check_takes_none() {
    let app = app();
    let mut body = example();
    body["stops"] = json!([]);
    let res = create(&app, LINH, body.clone()).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/stops"]);

    let res = send(&app, Method::POST, "/itineraries/check", LINH, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["stops"], json!([]));
    assert_eq!(res.json["complete"], true);

    let stop = json!({ "placeId": "p001", "start": "09:00", "end": "09:05" });
    let mut body = example();
    body["stops"] = Value::Array(vec![stop; 13]);
    let res = create(&app, LINH, body).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/stops"]);
}

// ---------- section 4.1: check ----------

#[tokio::test]
async fn s4_1_check_fills_names_prices_and_travel_and_saves_nothing() {
    let store = store();
    let app = app_with(store.clone());
    let res = send(
        &app,
        Method::POST,
        "/itineraries/check",
        LINH,
        Some(example()),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.headers["content-type"], "application/json");
    // Stops come back in time order, whatever order they were sent in.
    let stops = res.json["stops"].as_array().unwrap();
    assert_eq!(stops[0]["placeId"], "p001");
    assert_eq!(stops[0]["name"], "Quán Một");
    assert_eq!(stops[0]["travelMinutesFromPrevious"], Value::Null);
    assert_eq!(stops[0]["items"][0]["unitPriceVnd"], 30_000);
    assert_eq!(stops[0]["costPerPersonVnd"], 60_000);
    assert_eq!(stops[1]["placeId"], "p002");
    assert_eq!(stops[1]["travelMinutesFromPrevious"], 20);
    assert_eq!(
        res.json["cost"],
        json!({ "perPersonVnd": 105000, "people": 2, "totalVnd": 210000,
                "budgetPerPersonVnd": 500000 })
    );
    assert_eq!(res.json["violations"], json!([]));
    assert_eq!(res.json["complete"], true);
    assert!(store.is_empty());
}

#[tokio::test]
async fn s4_1_violations_are_part_of_the_200() {
    let app = app();
    let mut body = rushed();
    // The unknown item is dropped, so only the 45 000 of the other stop count against the cap.
    body["request"]["budgetPerPersonVnd"] = json!(40_000);
    body["stops"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "placeId": "p999", "start": "13:00", "end": "14:00" }));
    body["stops"][1]["items"] = json!([{ "itemId": "p002-a", "quantity": 1 }]);
    let res = send(&app, Method::POST, "/itineraries/check", LINH, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    let mut found = rules(&res.json);
    found.sort();
    assert_eq!(
        found,
        [
            "over-budget",
            "travel-too-long",
            "unknown-item",
            "unknown-place"
        ]
    );
    assert_eq!(res.json["complete"], false);
}

// ---------- section 4.2: create ----------

#[tokio::test]
async fn s4_2_create_answers_201_with_the_saved_itinerary() {
    let app = app();
    let mut body = example();
    body["conversationId"] = json!(LINH_CHAT);
    body["source"] = json!("agent");
    // Amounts a client sends are ignored: the server computes them.
    body["cost"] = json!({ "perPersonVnd": 1 });
    let res = create(&app, LINH, body).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    let id = res.json["id"].as_str().unwrap();
    assert_eq!(res.headers["location"], format!("/itineraries/{id}"));
    assert_eq!(res.json["title"], "Thứ Bảy cà phê");
    assert_eq!(res.json["source"], "agent");
    assert_eq!(res.json["conversationId"], json!(LINH_CHAT));
    assert_eq!(res.json["origin"], "227 Nguyễn Văn Cừ, Quận 5");
    assert_eq!(res.json["request"], request());
    let stops = res.json["stops"].as_array().unwrap();
    assert_eq!(stops.len(), 2);
    assert_eq!(stops[0]["placeId"], "p001");
    assert_eq!(stops[0]["note"], Value::Null);
    assert_eq!(stops[1]["note"], "Ngồi tầng 2");
    assert_eq!(res.json["cost"]["perPersonVnd"], 105_000);
    assert_eq!(res.json["violations"], json!([]));
    assert_eq!(res.json["complete"], true);
    assert_eq!(res.json["createdAt"], res.json["updatedAt"]);

    // 4.4 reads back the same itinerary.
    let read = send(&app, Method::GET, &format!("/itineraries/{id}"), LINH, None).await;
    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(read.json, res.json);
}

#[tokio::test]
async fn s4_2_source_defaults_to_manual_and_a_foreign_conversation_is_not_kept() {
    let app = app();
    let mut body = example();
    body.as_object_mut().unwrap().remove("source");
    body["conversationId"] = json!(MINH_CHAT);
    body["origin"] = json!("   ");
    let res = create(&app, LINH, body).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["source"], "manual");
    assert_eq!(res.json["conversationId"], Value::Null);
    assert_eq!(res.json["origin"], Value::Null);
}

#[tokio::test]
async fn s4_2_an_itinerary_with_a_violation_is_422_and_is_not_saved() {
    let store = store();
    let app = app_with(store.clone());
    let res = create(&app, LINH, rushed()).await;
    assert_problem(&res, ProblemType::PlanRejected);
    assert_eq!(rules(&res.json), ["travel-too-long"]);
    assert_eq!(res.json["violations"][0]["placeId"], "p002");
    assert!(store.is_empty());
}

/// Saves `body` as Linh and expects `422 plan-rejected` naming `rule`, with nothing stored.
/// One case per request a reviewer sends to Save (rubric criterion 4); the gap shorter than the
/// ride is `s4_2_an_itinerary_with_a_violation_is_422_and_is_not_saved` above.
async fn save_is_rejected_for(body: Value, rule: &str) {
    let store = store();
    let app = app_with(store.clone());
    let res = create(&app, LINH, body).await;
    assert_problem(&res, ProblemType::PlanRejected);
    assert!(
        rules(&res.json).iter().any(|r| r == rule),
        "{rule} missing from {}",
        res.json
    );
    assert!(store.is_empty(), "a rejected plan was stored");
}

#[tokio::test]
async fn s4_2_save_rejects_a_stop_while_the_place_is_closed() {
    let mut body = example();
    // Quán Một opens at 08:00; the day starts at 05:00 so only the opening hours are broken.
    body["request"]["start"] = json!("05:00");
    body["stops"][1]["start"] = json!("06:00");
    body["stops"][1]["end"] = json!("07:00");
    save_is_rejected_for(body, "outside-opening-hours").await;
}

#[tokio::test]
async fn s4_2_save_rejects_an_invented_place() {
    let mut body = example();
    body["stops"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "placeId": "p999", "start": "13:00", "end": "14:00" }));
    save_is_rejected_for(body, "unknown-place").await;
}

#[tokio::test]
async fn s4_2_save_rejects_an_invented_menu_item() {
    let mut body = example();
    body["stops"][1]["items"] = json!([{ "itemId": "p001-invented", "quantity": 1 }]);
    save_is_rejected_for(body, "unknown-item").await;
}

#[tokio::test]
async fn s4_2_save_rejects_a_plan_over_the_cap_per_person() {
    let mut body = example();
    // The two stops cost 105 000 per person (2 × 30 000 + 45 000).
    body["request"]["budgetPerPersonVnd"] = json!(100_000);
    save_is_rejected_for(body, "over-budget").await;
}

// ---------- section 4.2: Idempotency-Key ----------

/// `POST /itineraries` as `user` with the given `Idempotency-Key` headers.
async fn create_with_keys(app: &Router, user: Uuid, body: &Value, keys: &[&str]) -> Res {
    let mut b = Request::builder()
        .method(Method::POST)
        .uri("/itineraries")
        .header("authorization", format!("Bearer {}", token(user)))
        .header("content-type", "application/json");
    for k in keys {
        b = b.header("idempotency-key", *k);
    }
    send_raw(app, b.body(Body::from(body.to_string())).unwrap()).await
}

async fn create_keyed(app: &Router, user: Uuid, body: &Value, key: &str) -> Res {
    create_with_keys(app, user, body, &[key]).await
}

fn replayed(res: &Res) -> bool {
    res.headers
        .get("idempotent-replayed")
        .is_some_and(|v| v == "true")
}

#[tokio::test]
async fn s4_2_the_same_key_and_body_saves_once() {
    let store = store();
    let app = app_with(store.clone());
    let first = create_keyed(&app, LINH, &example(), "save-1").await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.json);
    assert!(!replayed(&first));
    let again = create_keyed(&app, LINH, &example(), "save-1").await;
    assert_eq!(again.status, StatusCode::CREATED, "{}", again.json);
    assert!(replayed(&again));
    assert_eq!(again.json["id"], first.json["id"]);
    assert_eq!(again.headers["location"], first.headers["location"]);
    assert_eq!(store.len(), 1, "pressing Save twice made two itineraries");
}

#[tokio::test]
async fn s4_2_the_same_key_with_another_body_is_422_and_saves_nothing_more() {
    let store = store();
    let app = app_with(store.clone());
    let first = create_keyed(&app, LINH, &example(), "save-1").await;
    assert_eq!(first.status, StatusCode::CREATED);
    let mut other = example();
    other["title"] = json!("Một lịch khác");
    let res = create_keyed(&app, LINH, &other, "save-1").await;
    assert_problem(&res, ProblemType::IdempotencyKeyReused);
    assert_eq!(store.len(), 1);
}

#[tokio::test]
async fn s4_2_keys_belong_to_the_caller() {
    let store = store();
    let app = app_with(store.clone());
    let linh = create_keyed(&app, LINH, &example(), "shared-key").await;
    let minh = create_keyed(&app, MINH, &example(), "shared-key").await;
    assert_eq!(linh.status, StatusCode::CREATED);
    assert_eq!(minh.status, StatusCode::CREATED);
    assert!(!replayed(&minh));
    assert_ne!(linh.json["id"], minh.json["id"]);
    assert_eq!(store.len(), 2);
}

#[tokio::test]
async fn s4_2_a_malformed_key_is_400_and_saves_nothing() {
    let store = store();
    let app = app_with(store.clone());
    let long = "k".repeat(256);
    for keys in [
        vec![""],
        vec!["   "],
        vec![long.as_str()],
        vec!["khoá"],
        vec!["a", "b"],
    ] {
        let res = create_with_keys(&app, LINH, &example(), &keys).await;
        assert_problem(&res, ProblemType::IdempotencyKeyMissing);
    }
    assert!(store.is_empty());
    // 255 printable characters, spaces around them trimmed, is a key.
    let edge = format!("  {}  ", "k".repeat(255));
    let res = create_keyed(&app, LINH, &example(), &edge).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
}

#[tokio::test]
async fn s4_2_without_a_key_each_save_is_a_new_itinerary() {
    let store = store();
    let app = app_with(store.clone());
    assert_eq!(
        create(&app, LINH, example()).await.status,
        StatusCode::CREATED
    );
    assert_eq!(
        create(&app, LINH, example()).await.status,
        StatusCode::CREATED
    );
    assert_eq!(store.len(), 2);
}

#[tokio::test]
async fn s4_2_a_deleted_itinerary_frees_its_key() {
    let store = store();
    let app = app_with(store.clone());
    let first = create_keyed(&app, LINH, &example(), "save-1").await;
    let id = first.json["id"].as_str().unwrap().to_string();
    let gone = send(
        &app,
        Method::DELETE,
        &format!("/itineraries/{id}"),
        LINH,
        None,
    )
    .await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    let again = create_keyed(&app, LINH, &example(), "save-1").await;
    assert_eq!(again.status, StatusCode::CREATED, "{}", again.json);
    assert!(!replayed(&again));
    assert_ne!(again.json["id"], first.json["id"]);
}

#[tokio::test]
async fn s4_2_a_rejected_save_keeps_no_key() {
    let store = store();
    let app = app_with(store.clone());
    let res = create_keyed(&app, LINH, &rushed(), "save-1").await;
    assert_problem(&res, ProblemType::PlanRejected);
    // The fixed plan under the same key is saved: only a success holds a key.
    let res = create_keyed(&app, LINH, &example(), "save-1").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert!(!replayed(&res));
}

#[tokio::test]
async fn s4_2_fields_are_checked_before_the_rules() {
    let app = app();
    let mut body = rushed();
    body["title"] = json!("");
    let res = create(&app, LINH, body).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/title"]);
}

#[tokio::test]
async fn s4_2_an_account_without_a_profile_is_404_after_the_rules() {
    let store = store();
    let app = app_with(store.clone());
    // The rules run first: a broken itinerary is 422 even for this account.
    let res = create(&app, NO_PROFILE, rushed()).await;
    assert_problem(&res, ProblemType::PlanRejected);
    let res = create(&app, NO_PROFILE, example()).await;
    assert_problem(&res, ProblemType::ProfileNotFound);
    assert!(store.is_empty());
}

// ---------- sections 4.3 and 4.4: read ----------

#[tokio::test]
async fn s4_3_lists_only_the_callers_itineraries_last_saved_first() {
    let app = app();
    let first = saved(&app, LINH).await;
    let second = saved(&app, LINH).await;
    saved(&app, MINH).await;
    let res = send(&app, Method::GET, "/itineraries", LINH, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    let list = res.json["itineraries"].as_array().unwrap();
    let ids: Vec<&str> = list.iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(ids, [second.as_str(), first.as_str()]);
    let mut summary = list[0].clone();
    assert!(summary["updatedAt"].as_str().unwrap().ends_with('Z'));
    summary.as_object_mut().unwrap().remove("updatedAt");
    assert_eq!(
        summary,
        json!({ "id": second, "title": "Thứ Bảy cà phê", "source": "manual",
                "day": "2026-12-12", "start": "08:00", "end": "21:00", "people": 2,
                "dayCount": 1, "stopCount": 2, "tripId": null })
    );
}

#[tokio::test]
async fn s4_4_someone_elses_itinerary_a_missing_one_and_a_malformed_id_are_the_same_404() {
    let app = app();
    let id = saved(&app, LINH).await;
    let braces = format!("/itineraries/{{{id}}}");
    let simple = format!("/itineraries/{}", id.replace('-', ""));
    let missing = format!("/itineraries/{}", Uuid::from_u128(7));
    let mut bodies = Vec::new();
    for (user, path) in [
        (MINH, format!("/itineraries/{id}")),
        (LINH, missing),
        (LINH, "/itineraries/abc".to_string()),
        (LINH, simple),
        (LINH, braces.replace('{', "%7B").replace('}', "%7D")),
    ] {
        let res = send(&app, Method::GET, &path, user, None).await;
        assert_problem(&res, ProblemType::ItineraryNotFound);
        bodies.push(res.json);
    }
    assert!(bodies.windows(2).all(|w| w[0] == w[1]));
}

// ---------- section 4.5: replace ----------

#[tokio::test]
async fn s4_5_put_replaces_the_whole_itinerary_and_keeps_created_at() {
    let app = app();
    let id = saved(&app, LINH).await;
    let path = format!("/itineraries/{id}");
    let before = send(&app, Method::GET, &path, LINH, None).await.json;

    let body = json!({
        "title": "Chỉ một quán",
        "request": request(),
        // Every stop holds an item on Save (section 3.2 "Món ở mỗi điểm", 15 Dec 2026).
        "stops": [{ "placeId": "p002", "start": "14:00", "end": "15:00",
                    "items": [{ "itemId": "p002-a", "quantity": 1 }] }],
    });
    let res = send(&app, Method::PUT, &path, LINH, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["id"], id.as_str());
    assert_eq!(res.json["title"], "Chỉ một quán");
    assert_eq!(res.json["origin"], Value::Null);
    assert_eq!(res.json["stops"].as_array().unwrap().len(), 1);
    assert_eq!(res.json["cost"]["perPersonVnd"], 45_000);
    assert_eq!(res.json["createdAt"], before["createdAt"]);
    assert_ne!(res.json["updatedAt"], before["updatedAt"]);

    let after = send(&app, Method::GET, &path, LINH, None).await.json;
    assert_eq!(after, res.json);
}

#[tokio::test]
async fn s3_2_a_stop_with_no_item_is_no_item_on_post_and_put_but_not_on_check() {
    // Day 2 of a two-day trip: p001 with no item. The violation carries its day.
    let mut body = two_days();
    body["days"][1]["stops"][0]["items"] = json!([]);
    let store = store();
    let app = app_with(store.clone());
    let res = create(&app, LINH, body.clone()).await;
    assert_problem(&res, ProblemType::PlanRejected);
    assert_eq!(rules(&res.json), ["no-item"]);
    assert_eq!(res.json["violations"][0]["placeId"], "p001");
    assert_eq!(res.json["violations"][0]["day"], "2026-12-13");
    assert!(store.is_empty(), "a rejected plan was stored");

    let id = saved(&app, LINH).await;
    let path = format!("/itineraries/{id}");
    let before = send(&app, Method::GET, &path, LINH, None).await.json;
    let res = send(&app, Method::PUT, &path, LINH, Some(body.clone())).await;
    assert_problem(&res, ProblemType::PlanRejected);
    assert_eq!(rules(&res.json), ["no-item"]);
    let after = send(&app, Method::GET, &path, LINH, None).await.json;
    assert_eq!(after, before);

    // `check` does not run it (section 3.2): the manual editor says so itself.
    let res = send(&app, Method::POST, "/itineraries/check", LINH, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["violations"], json!([]));
}

#[tokio::test]
async fn s4_5_a_rejected_put_leaves_the_saved_itinerary_as_it_was() {
    let app = app();
    let id = saved(&app, LINH).await;
    let path = format!("/itineraries/{id}");
    let before = send(&app, Method::GET, &path, LINH, None).await.json;
    let res = send(&app, Method::PUT, &path, LINH, Some(rushed())).await;
    assert_problem(&res, ProblemType::PlanRejected);
    let after = send(&app, Method::GET, &path, LINH, None).await.json;
    assert_eq!(after, before);
}

#[tokio::test]
async fn s4_5_existence_is_checked_after_the_fields_and_before_the_rules() {
    let app = app();
    let id = saved(&app, LINH).await;
    let path = format!("/itineraries/{id}");
    // 6 before 7: a broken body is `validation` even on someone else's itinerary.
    let res = send(&app, Method::PUT, &path, MINH, Some(json!({}))).await;
    assert_problem(&res, ProblemType::Validation);
    // 7 before 8: someone else's itinerary is 404 even when the body breaks a rule.
    let res = send(&app, Method::PUT, &path, MINH, Some(rushed())).await;
    assert_problem(&res, ProblemType::ItineraryNotFound);
    // 2 before 3: a malformed id is 404 whatever the body is.
    let req = Request::put("/itineraries/abc")
        .header("authorization", format!("Bearer {}", token(LINH)))
        .body(Body::from("{"))
        .unwrap();
    assert_problem(&send_raw(&app, req).await, ProblemType::ItineraryNotFound);
    // Nothing changed for the owner.
    let read = send(&app, Method::GET, &path, LINH, None).await;
    assert_eq!(read.json["title"], "Thứ Bảy cà phê");
}

// ---------- section 4.6: delete ----------

#[tokio::test]
async fn s4_6_delete_is_204_then_the_id_is_404_and_only_the_owner_may() {
    let store = store();
    let app = app_with(store.clone());
    let id = saved(&app, LINH).await;
    let path = format!("/itineraries/{id}");

    let res = send(&app, Method::DELETE, &path, MINH, None).await;
    assert_problem(&res, ProblemType::ItineraryNotFound);
    assert_eq!(store.len(), 1);

    let res = send(&app, Method::DELETE, &path, LINH, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert_eq!(res.json, Value::Null);
    assert!(store.is_empty());

    for method in [Method::GET, Method::DELETE] {
        let res = send(&app, method, &path, LINH, None).await;
        assert_problem(&res, ProblemType::ItineraryNotFound);
    }
}

// ---------- section 2: the database ----------

#[tokio::test]
async fn s2_503_when_place_data_cannot_be_read() {
    let state = AppState::new(Db::disabled())
        .with_itineraries(store())
        .with_places(Arc::new(InMemoryPlaceStore {
            unavailable: true,
            ..places()
        }))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    let app = build_app(&config(), state);
    let res = create(&app, LINH, example()).await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
}

#[tokio::test]
async fn s2_503_when_no_database_is_configured() {
    // The default stores are the Postgres ones, and `Db::disabled()` has no pool.
    let state = AppState::new(Db::disabled()).with_auth(JwtVerifier::new(Some(SECRET)));
    let app = build_app(&config(), state);
    let res = send(&app, Method::GET, "/itineraries", LINH, None).await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
}

// ---------- rain-outdoor and the group amounts (section 3.2; agent.md section 4.5) ----------

/// 16 forecast days from `first`: every day 85% rain at 10:00 and 5% in every other hour.
fn wet_at_ten(first: NaiveDate) -> Vec<u8> {
    let days: Vec<String> = first
        .iter_days()
        .take(16)
        .map(|d| d.format("%Y-%m-%d").to_string())
        .collect();
    let mut time = Vec::new();
    let mut rain = Vec::new();
    for d in &days {
        for h in 0..24 {
            time.push(format!("{d}T{h:02}:00"));
            rain.push(if h == 10 { 85 } else { 5 });
        }
    }
    json!({
        "daily": {
            "time": days,
            "weather_code": vec![61; 16],
            "precipitation_probability_max": vec![85; 16],
            "precipitation_sum": vec![4.2; 16],
            "temperature_2m_max": vec![31.5; 16],
            "temperature_2m_min": vec![24.1; 16],
        },
        "hourly": { "time": time, "precipitation_probability": rain },
    })
    .to_string()
    .into_bytes()
}

/// The fixture with p002 outdoors, and a forecast whose first day is `today`.
fn app_with_forecast(store: Arc<InMemoryItineraryStore>, today: NaiveDate) -> Router {
    let mut data = places();
    data.places[1].indoor_outdoor = "outdoor".into();
    let now = today.and_hms_opt(3, 0, 0).unwrap().and_utc();
    let state = AppState::new(Db::disabled())
        .with_itineraries(store)
        .with_places(Arc::new(data))
        .with_auth(JwtVerifier::new(Some(SECRET)))
        .with_weather(
            Arc::new(FixedWeatherSource::new(Ok(wet_at_ten(today)))),
            Arc::new(move || now),
        );
    build_app(&config(), state)
}

fn trip_day() -> NaiveDate {
    NaiveDate::parse_from_str(request()["day"].as_str().unwrap(), "%Y-%m-%d").unwrap()
}

#[tokio::test]
async fn s3_2_an_outdoor_stop_in_a_wet_hour_is_reported_and_not_saved() {
    // `example()` has the outdoor p002 at 10:30–11:30, inside the wet hour 10:00.
    let store = store();
    let app = app_with_forecast(store.clone(), trip_day());
    let res = send(
        &app,
        Method::POST,
        "/itineraries/check",
        LINH,
        Some(example()),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(rules(&res.json), ["rain-outdoor"]);
    assert_eq!(res.json["violations"][0]["placeId"], "p002");

    let res = create(&app, LINH, example()).await;
    assert_problem(&res, ProblemType::PlanRejected);
    assert_eq!(res.json["violations"][0]["rule"], "rain-outdoor");
    assert!(store.is_empty());
}

#[tokio::test]
async fn s3_2_the_rain_rule_looks_only_seven_days_ahead() {
    // The trip is 7 days after "today": covered by the forecast, outside the rule's window.
    let today = trip_day() - chrono::Days::new(7);
    let app = app_with_forecast(store(), today);
    let res = create(&app, LINH, example()).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);

    // 6 days ahead is inside it.
    let app = app_with_forecast(store(), trip_day() - chrono::Days::new(6));
    let res = create(&app, LINH, example()).await;
    assert_problem(&res, ProblemType::PlanRejected);
}

#[tokio::test]
async fn s3_2_without_a_forecast_the_rain_rule_does_not_run() {
    let mut data = places();
    data.places[1].indoor_outdoor = "outdoor".into();
    let state = AppState::new(Db::disabled())
        .with_itineraries(store())
        .with_places(Arc::new(data))
        .with_auth(JwtVerifier::new(Some(SECRET)))
        .with_weather(
            Arc::new(FixedWeatherSource::new(Err(SourceError("down".into())))),
            system_clock(),
        );
    let res = create(&build_app(&config(), state), LINH, example()).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
}

/// The fixture with p002 outdoors and a weather source that fails: no forecast for any day.
fn app_without_forecast() -> Router {
    let mut data = places();
    data.places[1].indoor_outdoor = "outdoor".into();
    let state = AppState::new(Db::disabled())
        .with_itineraries(store())
        .with_places(Arc::new(data))
        .with_auth(JwtVerifier::new(Some(SECRET)))
        .with_weather(
            Arc::new(FixedWeatherSource::new(Err(SourceError("down".into())))),
            system_clock(),
        );
    build_app(&config(), state)
}

fn keys(v: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys
}

/// The one `rain-unchecked` warning of the outdoor p002, a RuleWarning of agent.md section 3.
fn assert_rain_unchecked_at_p002(warnings: &Value) {
    let list = warnings.as_array().expect("warnings is an array");
    assert_eq!(list.len(), 1, "{warnings}");
    assert_eq!(list[0]["rule"], "rain-unchecked");
    assert_eq!(list[0]["placeId"], "p002");
    assert!(
        list[0]["message"].as_str().unwrap().contains("Quán Hai"),
        "{warnings}"
    );
    assert_eq!(keys(&list[0]), ["message", "placeId", "rule"]);
}

#[tokio::test]
async fn s3_2_an_outdoor_stop_without_a_forecast_is_a_warning_and_still_saved() {
    let app = app_without_forecast();
    let res = send(
        &app,
        Method::POST,
        "/itineraries/check",
        LINH,
        Some(example()),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["violations"], json!([]));
    assert_eq!(res.json["complete"], true);
    assert_rain_unchecked_at_p002(&res.json["warnings"]);
    assert_rain_unchecked_at_p002(&res.json["days"][0]["warnings"]);

    // Not a violation: the save goes through, and the saved itinerary carries the warning.
    let res = create(&app, LINH, example()).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["complete"], true);
    assert_rain_unchecked_at_p002(&res.json["warnings"]);
    assert_rain_unchecked_at_p002(&res.json["days"][0]["warnings"]);
    let id = res.json["id"].as_str().unwrap();
    let read = send(&app, Method::GET, &format!("/itineraries/{id}"), LINH, None).await;
    assert_eq!(read.status, StatusCode::OK);
    assert_rain_unchecked_at_p002(&read.json["warnings"]);
}

#[tokio::test]
async fn s3_2_an_indoor_stop_without_a_forecast_has_no_warning() {
    // `app()` has no weather source and both places indoors.
    let app = app();
    let res = send(
        &app,
        Method::POST,
        "/itineraries/check",
        LINH,
        Some(example()),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["warnings"], json!([]));
    assert_eq!(res.json["days"][0]["warnings"], json!([]));
    let res = create(&app, LINH, example()).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["warnings"], json!([]));
    assert_eq!(res.json["days"][0]["warnings"], json!([]));
}

#[tokio::test]
async fn s3_2_with_a_forecast_an_outdoor_stop_has_no_warning() {
    // The outdoor p002 at 11:00–12:00, after the wet hour 10:00: the rain rule ran and passed.
    let mut body = example();
    body["stops"][0]["start"] = json!("11:00");
    body["stops"][0]["end"] = json!("12:00");
    let app = app_with_forecast(store(), trip_day());
    let res = send(
        &app,
        Method::POST,
        "/itineraries/check",
        LINH,
        Some(body.clone()),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["violations"], json!([]));
    assert_eq!(res.json["warnings"], json!([]));
    let res = create(&app, LINH, body).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["warnings"], json!([]));
}

#[tokio::test]
async fn s3_2_a_warning_of_one_day_names_that_day() {
    // Day 1 is 6 days ahead (forecast, rule runs), day 2 is 7 days ahead (rule cannot run).
    let mut body = two_days();
    body["days"][0]["stops"][0]["start"] = json!("11:00");
    body["days"][0]["stops"][0]["end"] = json!("12:00");
    body["days"][1]["stops"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "placeId": "p002", "start": "11:00", "end": "12:00" }));
    let app = app_with_forecast(store(), trip_day() - chrono::Days::new(6));
    let res = send(&app, Method::POST, "/itineraries/check", LINH, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["violations"], json!([]));
    assert_eq!(res.json["complete"], true);
    let warnings = res.json["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{}", res.json);
    assert_eq!(warnings[0]["rule"], "rain-unchecked");
    assert_eq!(warnings[0]["placeId"], "p002");
    assert_eq!(warnings[0]["day"], "2026-12-13");
    assert_eq!(res.json["days"][0]["warnings"], json!([]));
    assert_rain_unchecked_at_p002(&res.json["days"][1]["warnings"]);
}

#[tokio::test]
async fn s3_2_the_group_total_and_the_member_caps_are_checked() {
    // `example()` costs 105.000 each (2 × 30.000 + 45.000), 2 people: 210.000 in all.
    let app = app();
    let mut body = example();
    body["request"]["memberCapsVnd"] = json!([104_999]);
    body["request"]["groupBudgetVnd"] = json!(209_999);
    let res = send(
        &app,
        Method::POST,
        "/itineraries/check",
        LINH,
        Some(body.clone()),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(rules(&res.json), ["over-budget", "over-group-budget"]);
    assert_eq!(res.json["cost"]["budgetPerPersonVnd"], 104_999);
    assert_eq!(res.json["cost"]["groupBudgetVnd"], 209_999);
    assert_problem(&create(&app, LINH, body).await, ProblemType::PlanRejected);
}

#[tokio::test]
async fn s3_2_a_saved_itinerary_keeps_one_folded_amount() {
    let app = app();
    let mut body = example();
    // Budget 500.000, lowest cap 300.000, group total 250.001 for 2: 125.000 each.
    body["request"]["memberCapsVnd"] = json!([400_000, 300_000]);
    body["request"]["groupBudgetVnd"] = json!(250_001);
    let res = create(&app, LINH, body).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["request"]["budgetPerPersonVnd"], 125_000);
    assert!(res.json["request"].get("groupBudgetVnd").is_none());
    assert!(res.json["request"].get("memberCapsVnd").is_none());
    assert_eq!(res.json["cost"]["budgetPerPersonVnd"], 125_000);

    let id = res.json["id"].as_str().unwrap();
    let read = send(&app, Method::GET, &format!("/itineraries/{id}"), LINH, None).await;
    assert_eq!(read.json["request"]["budgetPerPersonVnd"], 125_000);
    assert_eq!(read.json["complete"], true);
}

#[tokio::test]
async fn s3_2_bad_group_amounts_are_validation_errors() {
    let app = app();
    let mut body = example();
    body["request"]["groupBudgetVnd"] = json!(-1);
    // Three caps for two people.
    body["request"]["memberCapsVnd"] = json!([1, 2, 3]);
    let res = create(&app, LINH, body).await;
    assert_problem(&res, ProblemType::Validation);
    let mut at: Vec<&str> = res.json["errors"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["pointer"].as_str())
        .collect();
    at.sort_unstable();
    assert_eq!(at, ["/request/groupBudgetVnd", "/request/memberCapsVnd"]);
}

// ---------- section 3.2: trips of several days ----------

/// Two days: `example()`'s stops on 2026-12-12, then Quán Một again on 2026-12-13 (30.000).
fn two_days() -> Value {
    let mut body = example();
    let first = body["stops"].take();
    body.as_object_mut().unwrap().remove("stops");
    body["days"] = json!([
        { "stops": first },
        { "stops": [{ "placeId": "p001", "start": "09:00", "end": "10:00",
                      "items": [{ "itemId": "p001-a", "quantity": 1 }], "note": "Lần hai" }] },
    ]);
    body
}

#[tokio::test]
async fn s3_2_a_trip_of_several_days_is_saved_and_read_day_by_day() {
    let app = app();
    let res = create(&app, LINH, two_days()).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["dayCount"], 2);
    let days = res.json["days"].as_array().unwrap();
    assert_eq!(days.len(), 2);
    assert_eq!(days[0]["day"], "2026-12-12");
    assert_eq!(days[1]["day"], "2026-12-13");
    assert_eq!(days[0]["stops"].as_array().unwrap().len(), 2);
    // The same place on another day is allowed, and each day starts without travel.
    assert_eq!(days[1]["stops"][0]["placeId"], "p001");
    assert_eq!(
        days[1]["stops"][0]["travelMinutesFromPrevious"],
        Value::Null
    );
    assert_eq!(days[1]["stops"][0]["note"], "Lần hai");
    assert_eq!(days[0]["cost"]["perPersonVnd"], 105_000);
    assert_eq!(days[1]["cost"]["perPersonVnd"], 30_000);
    assert_eq!(days[1]["cost"]["budgetPerPersonVnd"], 500_000);
    // `stops` is every stop, day by day; `cost` is the whole trip.
    assert_eq!(res.json["stops"].as_array().unwrap().len(), 3);
    assert_eq!(res.json["cost"]["perPersonVnd"], 135_000);
    assert_eq!(res.json["cost"]["totalVnd"], 270_000);
    assert_eq!(res.json["complete"], true);

    let id = res.json["id"].as_str().unwrap();
    let read = send(&app, Method::GET, &format!("/itineraries/{id}"), LINH, None).await;
    assert_eq!(read.json, res.json);
    let list = send(&app, Method::GET, "/itineraries", LINH, None).await;
    assert_eq!(list.json["itineraries"][0]["dayCount"], 2);
    assert_eq!(list.json["itineraries"][0]["stopCount"], 3);
}

#[tokio::test]
async fn s3_2_the_budget_is_for_the_whole_trip() {
    let app = app();
    // Each day fits 120.000 a person, the two days together (135.000) do not.
    let mut body = two_days();
    body["request"]["budgetPerPersonVnd"] = json!(120_000);
    body["request"]["groupBudgetVnd"] = json!(269_999);
    let res = send(
        &app,
        Method::POST,
        "/itineraries/check",
        LINH,
        Some(body.clone()),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(rules(&res.json), ["over-budget", "over-group-budget"]);
    let violations = res.json["violations"].as_array().unwrap();
    assert!(violations.iter().all(|v| v.get("day").is_none()));
    assert_eq!(violations[0]["amountVnd"], 135_000);
    assert_eq!(violations[0]["limitVnd"], 120_000);
    assert_eq!(res.json["days"][0]["violations"], json!([]));
    assert_eq!(res.json["days"][1]["violations"], json!([]));
    assert_problem(&create(&app, LINH, body).await, ProblemType::PlanRejected);
}

#[tokio::test]
async fn s3_2_a_violation_of_one_day_names_that_day() {
    let app = app();
    let mut body = two_days();
    // Day 2: Quán Hai five minutes after Quán Một, 20 minutes apart.
    body["days"][1]["stops"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "placeId": "p002", "start": "10:05", "end": "11:00" }));
    let res = send(&app, Method::POST, "/itineraries/check", LINH, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(rules(&res.json), ["travel-too-long"]);
    assert_eq!(res.json["violations"][0]["day"], "2026-12-13");
    assert_eq!(res.json["days"][0]["violations"], json!([]));
    assert_eq!(
        res.json["days"][1]["violations"][0]["rule"],
        "travel-too-long"
    );
    assert!(res.json["days"][1]["violations"][0].get("day").is_none());
    assert_eq!(res.json["complete"], false);
}

#[tokio::test]
async fn s3_2_days_holds_one_to_seven_days_each_with_its_own_pointers() {
    let app = app();
    for days in [
        json!([]),
        json!(vec![json!({ "stops": [] }); 8]),
        json!("2"),
    ] {
        let mut body = two_days();
        body["days"] = days;
        let res = create(&app, LINH, body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["/days"]);
    }

    let mut body = two_days();
    body["days"][0]["stops"][0]["placeId"] = json!("x1");
    body["days"][1] = json!({ "stops": [] });
    let res = create(&app, LINH, body.clone()).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/days/0/stops/0/placeId", "/days/1/stops"]);

    // A check takes a day without stops; it is still listed in `days`.
    body["days"][0]["stops"][0]["placeId"] = json!("p002");
    let res = send(&app, Method::POST, "/itineraries/check", LINH, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["dayCount"], 2);
    assert_eq!(res.json["days"][1]["stops"], json!([]));
}

#[tokio::test]
async fn s3_2_seven_days_and_days_wins_over_stops() {
    let app = app();
    let mut body = two_days();
    let one = body["days"][1].clone();
    body["days"] = json!(vec![one; 7]);
    body["stops"] = json!("ignored when days is there");
    let res = create(&app, LINH, body).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["dayCount"], 7);
    assert_eq!(res.json["days"][6]["day"], "2026-12-18");
    assert_eq!(res.json["cost"]["perPersonVnd"], 210_000);
}
