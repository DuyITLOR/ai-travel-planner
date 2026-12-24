//! The `public-holiday` warning of docs/contract/itineraries.md 3.2 "Ngày lễ" (and agent.md
//! 4.5 "Ngày lễ"): a trip day that is a public holiday, at any distance from today, carries one
//! non-blocking warning. The holidays come from a `FixedWeatherSource`: no network.

use std::{collections::HashMap, sync::Arc};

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
    weather::source::{FixedWeatherSource, SourceError},
};
use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use chrono::{TimeZone, Utc};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const SECRET: &str = "itineraries-holiday-test-secret-not-a-real-one";
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);

fn place() -> Place {
    let hours: HashMap<String, Vec<Vec<String>>> =
        ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
            .into_iter()
            .map(|d| (d.to_string(), vec![vec!["08:00".into(), "22:00".into()]]))
            .collect();
    Place {
        id: "p001".into(),
        name: "Quán Một".into(),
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
    InMemoryPlaceStore {
        places: vec![place()],
        menu: vec![MenuItem {
            item_id: "p001-a".into(),
            place_id: "p001".into(),
            name: "Cà phê".into(),
            kind: "drink".into(),
            price_vnd: 30_000,
        }],
        travel: vec![TravelTime {
            from_place_id: "p001".into(),
            to_place_id: "p001".into(),
            minutes: 0,
        }],
        unavailable: false,
    }
}

/// Nager.Date's answer for 2027: New Year's Day only.
fn holidays_2027() -> Vec<u8> {
    json!([{ "date": "2027-01-01", "localName": "Tết Dương lịch", "name": "New Year's Day",
             "global": true }])
    .to_string()
    .into_bytes()
}

/// Today is 2026-12-23: 2027 is outside the 16-day forecast for most of its days.
fn app(holidays: Result<Vec<u8>, SourceError>) -> Router {
    let source = FixedWeatherSource::new(Err(SourceError("no forecast in this test".into())))
        .with_holidays(2027, holidays);
    let now = Utc
        .with_ymd_and_hms(2026, 12, 23, 3, 0, 0)
        .single()
        .unwrap();
    let itineraries = Arc::new(InMemoryItineraryStore::default());
    itineraries.insert_account(LINH);
    let state = AppState::new(Db::disabled())
        .with_itineraries(itineraries)
        .with_places(Arc::new(places()))
        .with_auth(JwtVerifier::new(Some(SECRET)))
        .with_weather(Arc::new(source), Arc::new(move || now));
    let config = Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    };
    build_app(&config, state)
}

fn body(day: &str) -> Value {
    json!({
        "title": "Đầu năm",
        "request": { "day": day, "start": "08:00", "end": "21:00", "people": 1,
                     "budgetPerPersonVnd": 500000, "interests": [] },
        "stops": [
            { "placeId": "p001", "start": "09:00", "end": "10:00",
              "items": [{ "itemId": "p001-a", "quantity": 1 }] },
        ],
    })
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

async fn send(
    app: &Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {}", token(LINH)));
    let body = match body {
        Some(v) => {
            b = b.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let res = app.clone().oneshot(b.body(body).unwrap()).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn holiday_warnings(json: &Value) -> Vec<Value> {
    json["warnings"]
        .as_array()
        .expect("warnings is an array")
        .iter()
        .filter(|w| w["rule"] == "public-holiday")
        .cloned()
        .collect()
}

#[tokio::test]
async fn s3_2_a_trip_on_a_holiday_is_warned_in_check_save_and_read() {
    let app = app(Ok(holidays_2027()));
    let expected = json!({
        "rule": "public-holiday",
        "message": "Ngày 01/01 là ngày lễ (Tết Dương lịch): nhiều nơi đông hơn, giờ mở có thể khác.",
    });

    let (status, json) = send(
        &app,
        Method::POST,
        "/itineraries/check",
        Some(body("2027-01-01")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{json}");
    let warned = holiday_warnings(&json);
    assert_eq!(warned.len(), 1, "{json}");
    assert_eq!(warned[0]["rule"], expected["rule"]);
    assert_eq!(warned[0]["message"], expected["message"]);
    assert!(warned[0].get("placeId").is_none_or(Value::is_null));
    assert_eq!(json["complete"], true, "a warning never blocks");

    let (status, json) = send(&app, Method::POST, "/itineraries", Some(body("2027-01-01"))).await;
    assert_eq!(status, StatusCode::CREATED, "{json}");
    assert_eq!(holiday_warnings(&json).len(), 1, "{json}");
    assert_eq!(
        json["warnings"].as_array().unwrap().last(),
        Some(&warned[0])
    );

    let path = format!("/itineraries/{}", json["id"].as_str().unwrap());
    let (_, json) = send(&app, Method::GET, &path, None).await;
    assert_eq!(holiday_warnings(&json).len(), 1, "{json}");
}

#[tokio::test]
async fn s3_2_another_day_has_no_holiday_warning() {
    let app = app(Ok(holidays_2027()));
    let (status, json) = send(
        &app,
        Method::POST,
        "/itineraries/check",
        Some(body("2027-01-02")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert!(holiday_warnings(&json).is_empty(), "{json}");
}

#[tokio::test]
async fn s3_2_holidays_that_cannot_be_read_never_stop_a_save() {
    let app = app(Err(SourceError("down".into())));
    let (status, json) = send(&app, Method::POST, "/itineraries", Some(body("2027-01-01"))).await;
    assert_eq!(status, StatusCode::CREATED, "{json}");
    assert!(holiday_warnings(&json).is_empty(), "{json}");
}
