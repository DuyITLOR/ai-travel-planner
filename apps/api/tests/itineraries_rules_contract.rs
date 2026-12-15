//! The schedule rules of docs/contract/agent.md section 4.5 on Save (`POST /itineraries`,
//! docs/contract/itineraries.md) and in the validator itself: two stops with no travel time
//! between them, a stop across the midday break, and a stop with no item (`no-item`, Save only:
//! docs/contract/itineraries.md 3.2 "Món ở mỗi điểm"). Status and title come from the contract
//! file; in-memory stores, a fixed secret, no network.

use std::{collections::HashMap, sync::Arc};

use atp_api::{
    AppState,
    agent::{
        model::{MenuItem, Place, PlaceData, TravelTime, TripRequest},
        store::InMemoryPlaceStore,
        validator::{self, DraftItem, DraftStop},
    },
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    config::Config,
    db::Db,
    itineraries::store::InMemoryItineraryStore,
};
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const SECRET: &str = "itineraries-rules-contract-test-secret-not-a-real-one";
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c33);

fn place(id: &str, periods: &[(&str, &str)]) -> Place {
    let day: Vec<Vec<String>> = periods
        .iter()
        .map(|(a, b)| vec![a.to_string(), b.to_string()])
        .collect();
    Place {
        id: id.into(),
        name: format!("Điểm {id}"),
        category: "museum".into(),
        district: "Quận 1".into(),
        indoor_outdoor: "indoor".into(),
        ticket_price_vnd: Some(0),
        price_level: 1,
        typical_duration_min: 60,
        opening_hours: ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
            .into_iter()
            .map(|d| (d.to_string(), day.clone()))
            .collect::<HashMap<_, _>>(),
        interests: vec![],
    }
}

fn item(place: &str) -> MenuItem {
    MenuItem {
        item_id: format!("{place}-a"),
        place_id: place.into(),
        name: "Vé vào cửa".into(),
        kind: "ticket".into(),
        price_vnd: 20_000,
    }
}

/// p001 open all day, p002 closed for lunch 11:30–13:30, p003 open all day but with no travel
/// time to or from any other place. p001 and p002 are 10 minutes apart.
fn places() -> (Vec<Place>, Vec<MenuItem>, Vec<TravelTime>) {
    let travel = |a: &str, b: &str| TravelTime {
        from_place_id: a.into(),
        to_place_id: b.into(),
        minutes: 10,
    };
    (
        vec![
            place("p001", &[("07:00", "22:00")]),
            place("p002", &[("07:00", "11:30"), ("13:30", "17:00")]),
            place("p003", &[("07:00", "22:00")]),
        ],
        vec![item("p001"), item("p002"), item("p003")],
        vec![travel("p001", "p002"), travel("p002", "p001")],
    )
}

fn app() -> (Router, Arc<InMemoryItineraryStore>) {
    let (places, menu, travel) = places();
    let store = InMemoryItineraryStore::default();
    store.insert_account(LINH);
    let store = Arc::new(store);
    let state = AppState::new(Db::disabled())
        .with_itineraries(store.clone())
        .with_places(Arc::new(InMemoryPlaceStore {
            places,
            menu,
            travel,
            unavailable: false,
        }))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    let config = Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    };
    (build_app(&config, state), store)
}

fn token() -> String {
    let exp = chrono::Utc::now().timestamp() + 3600;
    encode(
        &Header::default(),
        &json!({ "sub": LINH, "aud": AUDIENCE, "exp": exp, "role": "authenticated" }),
        &EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
    )
    .unwrap()
}

async fn save(app: &Router, stops: Value) -> (StatusCode, Value) {
    let body = json!({
        "title": "Một ngày",
        "source": "manual",
        // 2026-12-12 is a Saturday.
        "request": { "day": "2026-12-12", "start": "08:00", "end": "21:00", "people": 2,
                     "budgetPerPersonVnd": 500000, "interests": ["history"] },
        "stops": stops,
    });
    let req = Request::builder()
        .method(Method::POST)
        .uri("/itineraries")
        .header("authorization", format!("Bearer {}", token()))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// Status and title of `slug` in the problem table of docs/contract/itineraries.md section 2.
fn contract_problem(slug: &str) -> (u16, String) {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/contract/itineraries.md"
    ))
    .unwrap();
    text.lines()
        .filter(|l| l.starts_with('|'))
        .find_map(|l| {
            let cells: Vec<&str> = l.split('|').map(str::trim).collect();
            (cells.get(1)? == &format!("`{slug}`"))
                .then(|| (cells[2].parse().expect("a status"), cells[3].to_string()))
        })
        .unwrap_or_else(|| panic!("{slug} is not in the contract's problem table"))
}

fn rules(body: &Value) -> Vec<String> {
    body["violations"]
        .as_array()
        .map(|v| {
            v.iter()
                .filter_map(|x| x["rule"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

async fn assert_rejected(stops: Value, rule: &str) {
    let (app, store) = app();
    let (status, body) = save(&app, stops).await;
    let (want_status, want_title) = contract_problem("plan-rejected");
    assert_eq!(status.as_u16(), want_status, "{body}");
    assert_eq!(body["title"], json!(want_title), "{body}");
    assert!(
        rules(&body).iter().any(|r| r == rule),
        "{rule} missing from {body}"
    );
    assert!(store.is_empty(), "a rejected plan was stored");
}

fn stop(place: &str, start: &str, end: &str) -> Value {
    json!({ "placeId": place, "start": start, "end": end,
            "items": [{ "itemId": format!("{place}-a"), "quantity": 1 }] })
}

#[tokio::test]
async fn save_rejects_two_stops_with_no_travel_time_between_them() {
    // Three hours between the stops, but no known route from p001 to p003.
    assert_rejected(
        json!([
            stop("p001", "08:00", "09:00"),
            stop("p003", "12:00", "13:00")
        ]),
        "travel-too-long",
    )
    .await;
}

#[tokio::test]
async fn save_rejects_a_stop_across_the_midday_break() {
    assert_rejected(
        json!([stop("p002", "11:00", "14:00")]),
        "outside-opening-hours",
    )
    .await;
}

#[tokio::test]
async fn save_accepts_the_same_stops_when_the_rules_hold() {
    let (app, store) = app();
    let (status, body) = save(
        &app,
        json!([
            stop("p001", "08:00", "09:00"),
            stop("p002", "09:10", "11:30")
        ]),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(!store.is_empty());
}

#[tokio::test]
async fn save_rejects_a_stop_with_no_item_as_no_item() {
    // `stops[].items` empty or missing is `no-item` on Save (itineraries.md 3.2 "Món ở mỗi điểm").
    for bare in [
        json!({ "placeId": "p001", "start": "08:00", "end": "09:00", "items": [] }),
        json!({ "placeId": "p001", "start": "08:00", "end": "09:00" }),
    ] {
        assert_rejected(json!([bare]), "no-item").await;
    }
    let (app, _) = app();
    let (_, body) = save(
        &app,
        json!([
            stop("p001", "08:00", "09:00"),
            { "placeId": "p002", "start": "09:10", "end": "11:30" }
        ]),
    )
    .await;
    // Only the stop with no item, named by its place, and no day on a one-day itinerary.
    assert_eq!(rules(&body), ["no-item"], "{body}");
    assert_eq!(body["violations"][0]["placeId"], json!("p002"), "{body}");
    assert!(body["violations"][0].get("day").is_none(), "{body}");
}

// ---------- the validator itself ----------

fn data() -> PlaceData {
    let (places, menu, travel) = places();
    PlaceData::new(places, menu, travel)
}

fn request() -> TripRequest {
    TripRequest {
        day: "2026-12-12".into(),
        start: "08:00".into(),
        end: "21:00".into(),
        people: 2,
        budget_per_person_vnd: 500_000,
        interests: vec![],
        group_budget_vnd: None,
        member_caps_vnd: vec![],
    }
}

fn draft(place: &str, start: u32, end: u32) -> DraftStop {
    DraftStop {
        place_id: place.into(),
        start,
        end,
        items: vec![DraftItem {
            item_id: format!("{place}-a"),
            quantity: 1,
        }],
    }
}

fn all() -> std::collections::HashSet<String> {
    ["p001", "p002", "p003"].map(String::from).into()
}

#[test]
fn no_travel_time_between_two_stops_is_travel_too_long_on_the_later_stop() {
    let checked = validator::check(
        &request(),
        &[
            draft("p001", 8 * 60, 9 * 60),
            draft("p003", 12 * 60, 13 * 60),
        ],
        &all(),
        &data(),
    );
    assert_eq!(checked.rule_codes(), ["travel-too-long"]);
    assert_eq!(checked.violations[0].place_id.as_deref(), Some("p003"));
    assert_eq!(checked.stops[1].travel_minutes_from_previous, None);

    // The other way round too, and a first stop alone needs no travel time.
    let back = validator::check(
        &request(),
        &[
            draft("p003", 8 * 60, 9 * 60),
            draft("p001", 12 * 60, 13 * 60),
        ],
        &all(),
        &data(),
    );
    assert_eq!(back.rule_codes(), ["travel-too-long"]);
    let alone = validator::check(
        &request(),
        &[draft("p003", 8 * 60, 9 * 60)],
        &all(),
        &data(),
    );
    assert!(alone.violations.is_empty(), "{:?}", alone.violations);
}

#[test]
fn a_stop_across_the_midday_break_is_outside_opening_hours() {
    let checked = validator::check(
        &request(),
        &[draft("p002", 11 * 60, 14 * 60)],
        &all(),
        &data(),
    );
    assert_eq!(checked.rule_codes(), ["outside-opening-hours"]);
    // Inside either period is fine; ending exactly at the break is fine.
    for (a, b) in [(9 * 60, 11 * 60 + 30), (13 * 60 + 30, 15 * 60)] {
        let ok = validator::check(&request(), &[draft("p002", a, b)], &all(), &data());
        assert!(ok.violations.is_empty(), "{a}-{b}: {:?}", ok.violations);
    }
}

#[test]
fn a_stop_with_no_item_breaks_no_rule_and_costs_nothing() {
    let mut s = draft("p001", 8 * 60, 9 * 60);
    s.items.clear();
    let checked = validator::check(&request(), &[s], &all(), &data());
    assert!(checked.violations.is_empty(), "{:?}", checked.violations);
    assert_eq!(checked.cost.per_person_vnd, 0);
}
