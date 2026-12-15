//! Contract tests for docs/contract/itineraries.md section 3.2 "Điểm đã ghim" on a trip of
//! several days: every `days[].conversationId` of the caller brings the pins of its latest
//! `selection`, not only the top-level `conversationId`; a plan with no conversation has no pins
//! ("Lịch không có cuộc chat"). Stores are in memory, tokens use a fixed secret: no network.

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

const SECRET: &str = "itineraries-day-pins-test-secret-not-a-real-one";

const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const MINH: Uuid = Uuid::from_u128(0x0b7e_1d2c_1111_4222_8333_9444_5555_6666);
const LINH_CHAT: Uuid = Uuid::from_u128(0xc0de_0000_0000_4000_8000_0000_0000_0001);
const MINH_CHAT: Uuid = Uuid::from_u128(0xc0de_0000_0000_4000_8000_0000_0000_0002);
/// LINH's conversation of the second day of a trip.
const LINH_DAY2: Uuid = Uuid::from_u128(0xc0de_0000_0000_4000_8000_0000_0000_0003);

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

fn places() -> InMemoryPlaceStore {
    let travel = |a: &str, b: &str, minutes| TravelTime {
        from_place_id: a.into(),
        to_place_id: b.into(),
        minutes,
    };
    InMemoryPlaceStore {
        places: vec![place("p001", "Quán Một"), place("p002", "Quán Hai")],
        menu: vec![
            MenuItem {
                item_id: "p001-a".into(),
                place_id: "p001".into(),
                name: "Cà phê sữa".into(),
                kind: "drink".into(),
                price_vnd: 30_000,
            },
            MenuItem {
                item_id: "p002-a".into(),
                place_id: "p002".into(),
                name: "Trà đào".into(),
                kind: "drink".into(),
                price_vnd: 45_000,
            },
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

fn store() -> Arc<InMemoryItineraryStore> {
    let store = InMemoryItineraryStore::default();
    store.insert_account(LINH);
    store.insert_account(MINH);
    store.insert_conversation(LINH, LINH_CHAT);
    store.insert_conversation(MINH, MINH_CHAT);
    store.insert_conversation(LINH, LINH_DAY2);
    Arc::new(store)
}

fn app_with(store: Arc<InMemoryItineraryStore>) -> Router {
    let state = AppState::new(Db::disabled())
        .with_itineraries(store)
        .with_places(Arc::new(places()))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    let config = Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    };
    build_app(&config, state)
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

/// A two-day agent plan (2026-12-12 and 13): day 0 of `first`, day 1 of `second`; `day1` is the
/// stops of day 1 (`p001`, plus `p002` when `with_p002`).
fn two_days(first: Option<Uuid>, second: Option<Uuid>, with_p002: bool) -> Value {
    let stop = |place: &str, start: &str, end: &str| {
        json!({ "placeId": place, "start": start, "end": end,
                "items": [{ "itemId": format!("{place}-a"), "quantity": 1 }] })
    };
    let mut day1 = vec![stop("p001", "09:00", "10:00")];
    if with_p002 {
        day1.push(stop("p002", "10:30", "11:30"));
    }
    json!({
        "title": "Hai ngày cà phê",
        "source": if first.is_some() || second.is_some() { "agent" } else { "manual" },
        "conversationId": first,
        "request": { "day": "2026-12-12", "start": "08:00", "end": "21:00", "people": 2,
                     "budgetPerPersonVnd": 500000, "interests": ["cafe"] },
        "days": [
            { "conversationId": first, "stops": [stop("p001", "09:00", "10:00")] },
            { "conversationId": second, "stops": day1 },
        ],
    })
}

// ---------- request helper ----------

struct Res {
    status: StatusCode,
    headers: HeaderMap,
    json: Value,
}

async fn send(app: &Router, method: Method, path: &str, user: Uuid, body: Value) -> Res {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {}", token(user)))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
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

async fn create(app: &Router, user: Uuid, body: Value) -> Res {
    send(app, Method::POST, "/itineraries", user, body).await
}

// ---------- the contract's problem table ----------

/// `(status, title)` of `slug` in section 2, read from the contract file itself.
fn contract_row(slug: &str) -> (u16, String) {
    static TABLE: OnceLock<Vec<(String, u16, String)>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/contract/itineraries.md"
        );
        let doc = std::fs::read_to_string(path).expect("docs/contract/itineraries.md exists");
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

/// `422 plan-rejected` as the contract writes it, whose last violation is `pinned-missing` for
/// `place`.
fn assert_pinned_missing(res: &Res, place: &str) {
    let slug = ProblemType::PlanRejected.slug();
    let (status, title) = contract_row(slug);
    assert_eq!(res.status.as_u16(), status, "{}", res.json);
    assert_eq!(res.headers["content-type"], "application/problem+json");
    assert_eq!(res.json["type"], format!("{TYPE_BASE}{slug}"));
    assert_eq!(res.json["title"], title.as_str());
    let violations = res.json["violations"].as_array().expect("violations");
    let last = violations.last().expect("at least one violation");
    assert_eq!(last["rule"], "pinned-missing", "{}", res.json);
    assert_eq!(last["placeId"], place, "{}", res.json);
}

fn pointers(res: &Res) -> Vec<String> {
    res.json["errors"]
        .as_array()
        .map(|e| {
            e.iter()
                .filter_map(|e| e["pointer"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

// ---------- section 3.2 "Điểm đã ghim", several days ----------

#[tokio::test]
async fn s3_2_the_pins_of_the_second_days_conversation_are_checked_on_save() {
    let store = store();
    store.insert_selection(LINH_CHAT, &["p001"]);
    store.insert_selection(LINH_DAY2, &["p002"]);
    let app = app_with(store.clone());

    let res = create(
        &app,
        LINH,
        two_days(Some(LINH_CHAT), Some(LINH_DAY2), false),
    )
    .await;
    assert_pinned_missing(&res, "p002");
    assert!(store.is_empty(), "a rejected plan must not be stored");

    let res = create(&app, LINH, two_days(Some(LINH_CHAT), Some(LINH_DAY2), true)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
}

#[tokio::test]
async fn s3_2_a_day_conversation_counts_without_a_top_level_one() {
    let store = store();
    store.insert_selection(LINH_DAY2, &["p002"]);
    let app = app_with(store.clone());

    let res = create(&app, LINH, two_days(None, Some(LINH_DAY2), false)).await;
    assert_pinned_missing(&res, "p002");
    assert!(store.is_empty());
}

#[tokio::test]
async fn s4_5_a_replace_checks_the_pins_of_every_day() {
    let store = store();
    store.insert_selection(LINH_DAY2, &["p002"]);
    let app = app_with(store);
    let res = create(&app, LINH, two_days(Some(LINH_CHAT), Some(LINH_DAY2), true)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    let path = format!("/itineraries/{}", res.json["id"].as_str().unwrap());

    let res = send(
        &app,
        Method::PUT,
        &path,
        LINH,
        two_days(Some(LINH_CHAT), Some(LINH_DAY2), false),
    )
    .await;
    assert_pinned_missing(&res, "p002");
}

#[tokio::test]
async fn s3_2_someone_elses_day_conversation_brings_no_pins() {
    let store = store();
    store.insert_selection(MINH_CHAT, &["p002"]);
    let app = app_with(store);

    let res = create(
        &app,
        LINH,
        two_days(Some(LINH_CHAT), Some(MINH_CHAT), false),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
}

#[tokio::test]
async fn s3_2_a_plan_with_no_conversation_has_no_pins() {
    let store = store();
    store.insert_selection(LINH_CHAT, &["p002"]);
    store.insert_selection(LINH_DAY2, &["p002"]);
    let app = app_with(store);

    let res = create(&app, LINH, two_days(None, None, false)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["conversationId"], Value::Null);
}

#[tokio::test]
async fn s3_2_a_day_conversation_that_is_not_a_uuid_is_a_validation_error() {
    let app = app_with(store());
    let mut body = two_days(Some(LINH_CHAT), None, false);
    body["days"][1]["conversationId"] = json!("not-a-uuid");

    let res = create(&app, LINH, body).await;
    let slug = ProblemType::Validation.slug();
    let (status, _) = contract_row(slug);
    assert_eq!(res.status.as_u16(), status, "{}", res.json);
    assert_eq!(pointers(&res), ["/days/1/conversationId"], "{}", res.json);
}
