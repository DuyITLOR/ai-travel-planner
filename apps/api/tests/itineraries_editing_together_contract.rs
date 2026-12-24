//! Contract tests for editing a group's itinerary together, following
//! docs/contract/itineraries.md (sections 2, 3.1 `version`, `updatedBy`, `canEdit`, 4 step 8a,
//! 4.5, 4.6). Section numbers in the test names point at that file. Itineraries, trips and place
//! data live in memory and tokens are checked against a fixed secret: no network.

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
    trips::{
        model::NewTrip,
        store::{InMemoryTripStore, TripStore},
    },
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

// ---------- fixture ----------

const SECRET: &str = "itineraries-editing-together-test-secret-not-a-real-one";
/// Creates the trip and saves the itinerary.
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
/// Joins the trip.
const MINH: Uuid = Uuid::from_u128(0x0b7e_1d2c_1111_4222_8333_9444_5555_6666);
/// Never joins.
const KHOA: Uuid = Uuid::from_u128(0x0c7e_1d2c_1111_4222_8333_9444_5555_7777);
/// LINH's agent conversation.
const LINH_CHAT: Uuid = Uuid::from_u128(0x5b1f_8f0e_2c6a_4d7e_9a43_0f6c_2d1e_8b77);
/// MINH's agent conversation.
const MINH_CHAT: Uuid = Uuid::from_u128(0x5b1f_8f0e_2c6a_4d7e_9a43_0f6c_2d1e_8b78);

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
    let item = |place: &str, id: &str, price| MenuItem {
        item_id: id.into(),
        place_id: place.into(),
        name: id.into(),
        kind: "drink".into(),
        price_vnd: price,
    };
    InMemoryPlaceStore {
        places: vec![place("p001", "Quán Một"), place("p002", "Quán Hai")],
        menu: vec![
            item("p001", "p001-a", 30_000),
            item("p002", "p002-a", 45_000),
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

fn example(trip: Option<Uuid>, title: &str) -> Value {
    json!({
        "title": title,
        "source": "agent",
        "conversationId": LINH_CHAT,
        "tripId": trip,
        "request": { "day": "2026-12-12", "start": "08:00", "end": "21:00", "people": 1,
                     "budgetPerPersonVnd": 500000, "interests": [] },
        "stops": [
            { "placeId": "p001", "start": "09:00", "end": "10:00",
              "items": [{ "itemId": "p001-a", "quantity": 2 }] },
            { "placeId": "p002", "start": "10:30", "end": "11:30",
              "items": [{ "itemId": "p002-a", "quantity": 1 }] },
        ],
    })
}

struct World {
    app: Router,
    trip: Uuid,
}

/// LINH's trip, which MINH joined; KHOA is in no trip.
async fn world() -> World {
    let trips = Arc::new(InMemoryTripStore::default());
    let itineraries = Arc::new(InMemoryItineraryStore::default());
    for (user, name) in [(LINH, "Linh"), (MINH, "Minh"), (KHOA, "Khoa")] {
        trips.insert_account(user, name);
        itineraries.insert_account(user);
        itineraries.insert_name(user, name);
    }
    itineraries.insert_conversation(LINH, LINH_CHAT);
    itineraries.insert_conversation(MINH, MINH_CHAT);
    let created = trips
        .create(
            LINH,
            NewTrip {
                name: "Cuối tuần".into(),
                budget_vnd: 1_000_000,
            },
        )
        .await
        .unwrap();
    let token = created.invite.expect("a new trip has an invite").token;
    trips.join(MINH, token).await.unwrap();
    itineraries.insert_trip_member(created.id, LINH);
    itineraries.insert_trip_member(created.id, MINH);
    let state = AppState::new(Db::disabled())
        .with_itineraries(itineraries)
        .with_trips(trips)
        .with_places(Arc::new(places()))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    let config = Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    };
    World {
        app: build_app(&config, state),
        trip: created.id,
    }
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

struct Res {
    status: StatusCode,
    json: Value,
}

async fn send(app: &Router, method: Method, path: &str, user: Uuid, body: Option<Value>) -> Res {
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {}", token(user)))
        .header("idempotency-key", Uuid::new_v4().to_string());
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
    Res {
        status,
        json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

/// LINH saves `example` into the trip; its path.
async fn saved_into_trip(w: &World) -> String {
    let res = send(
        &w.app,
        Method::POST,
        "/itineraries",
        LINH,
        Some(example(Some(w.trip), "Cà phê cả nhóm")),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    format!("/itineraries/{}", res.json["id"].as_str().unwrap())
}

/// Status and title of `slug` from the contract's table of section 2, not from the code.
fn contract_row(slug: &str) -> (u16, String) {
    static TABLE: OnceLock<Vec<(String, u16, String)>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/contract/itineraries.md"
        );
        let doc = std::fs::read_to_string(path).expect("the contract file");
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

fn assert_problem(res: &Res, kind: ProblemType) {
    let slug = kind.slug();
    let (status, title) = contract_row(slug);
    assert_eq!(res.status.as_u16(), status, "{slug}: {}", res.json);
    assert_eq!(res.json["type"], format!("{TYPE_BASE}{slug}"));
    assert_eq!(res.json["title"], title.as_str());
}

fn with_version(mut body: Value, version: i64) -> Value {
    body["version"] = json!(version);
    body
}

// ---------- 3.1 ----------

#[tokio::test]
async fn s3_1_a_new_itinerary_is_version_1_and_every_member_can_edit_it() {
    let w = world().await;
    let path = saved_into_trip(&w).await;

    let res = send(&w.app, Method::GET, &path, LINH, None).await;
    assert_eq!(res.json["version"], 1);
    assert_eq!(res.json["updatedBy"]["userId"], LINH.to_string());
    assert_eq!(res.json["updatedBy"]["displayName"], "Linh");
    assert_eq!(res.json["mine"], true);
    assert_eq!(res.json["canEdit"], true);

    let res = send(&w.app, Method::GET, &path, MINH, None).await;
    assert_eq!(res.json["mine"], false);
    assert_eq!(res.json["canEdit"], true);
}

#[tokio::test]
async fn s3_1_a_private_itinerary_is_edited_by_its_saver_only() {
    let w = world().await;
    let res = send(
        &w.app,
        Method::POST,
        "/itineraries",
        LINH,
        Some(example(None, "Riêng")),
    )
    .await;
    assert_eq!(res.json["canEdit"], true);
    let path = format!("/itineraries/{}", res.json["id"].as_str().unwrap());
    let res = send(
        &w.app,
        Method::PUT,
        &path,
        MINH,
        Some(example(None, "Của Minh")),
    )
    .await;
    assert_problem(&res, ProblemType::ItineraryNotFound);
}

// ---------- 4.5 ----------

#[tokio::test]
async fn s4_5_a_member_put_bumps_the_version_and_names_the_member() {
    let w = world().await;
    let path = saved_into_trip(&w).await;

    let body = with_version(example(Some(w.trip), "Của Minh"), 1);
    let res = send(&w.app, Method::PUT, &path, MINH, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["version"], 2);
    assert_eq!(res.json["updatedBy"]["userId"], MINH.to_string());
    assert_eq!(res.json["updatedBy"]["displayName"], "Minh");
    assert_eq!(res.json["mine"], false, "LINH stays the saver");

    let res = send(&w.app, Method::GET, &path, LINH, None).await;
    assert_eq!(res.json["title"], "Của Minh");
    assert_eq!(res.json["version"], 2);
    assert_eq!(res.json["mine"], true);
}

#[tokio::test]
async fn s4_5_a_stale_version_is_409_with_the_current_itinerary_and_nothing_written() {
    let w = world().await;
    let path = saved_into_trip(&w).await;
    let body = with_version(example(Some(w.trip), "Bản của Linh"), 1);
    let res = send(&w.app, Method::PUT, &path, LINH, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);

    let body = with_version(example(Some(w.trip), "Bản của Minh"), 1);
    let res = send(&w.app, Method::PUT, &path, MINH, Some(body)).await;
    assert_problem(&res, ProblemType::ItineraryConflict);
    let current = &res.json["current"];
    assert_eq!(current["title"], "Bản của Linh");
    assert_eq!(current["version"], 2);
    assert_eq!(current["updatedBy"]["displayName"], "Linh");
    assert_eq!(current["mine"], false, "as MINH reads it");

    let res = send(&w.app, Method::GET, &path, LINH, None).await;
    assert_eq!(res.json["title"], "Bản của Linh");
    assert_eq!(res.json["version"], 2);
}

#[tokio::test]
async fn s4_5_two_saves_of_the_same_version_never_both_succeed() {
    let w = world().await;
    let path = saved_into_trip(&w).await;
    let (a, b) = tokio::join!(
        send(
            &w.app,
            Method::PUT,
            &path,
            LINH,
            Some(with_version(example(Some(w.trip), "A"), 1)),
        ),
        send(
            &w.app,
            Method::PUT,
            &path,
            MINH,
            Some(with_version(example(Some(w.trip), "B"), 1)),
        ),
    );
    let ok = [a.status, b.status]
        .iter()
        .filter(|s| **s == StatusCode::OK)
        .count();
    assert_eq!(ok, 1, "{} / {}", a.json, b.json);
}

#[tokio::test]
async fn s4_5_a_group_itinerary_without_version_is_409_and_nothing_written() {
    let w = world().await;
    let path = saved_into_trip(&w).await;
    let res = send(
        &w.app,
        Method::PUT,
        &path,
        LINH,
        Some(with_version(example(Some(w.trip), "Bản của Linh"), 1)),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);

    // Neither the member nor the saver overwrites the group's copy without saying which one
    // they read.
    for user in [MINH, LINH] {
        let res = send(
            &w.app,
            Method::PUT,
            &path,
            user,
            Some(example(Some(w.trip), "Không có version")),
        )
        .await;
        assert_problem(&res, ProblemType::ItineraryConflict);
        assert_eq!(res.json["current"]["title"], "Bản của Linh");
        assert_eq!(res.json["current"]["version"], 2);
    }
    let res = send(&w.app, Method::GET, &path, LINH, None).await;
    assert_eq!(res.json["title"], "Bản của Linh");
    assert_eq!(res.json["version"], 2);
}

#[tokio::test]
async fn s4_5_a_private_itinerary_without_version_is_saved_as_before() {
    let w = world().await;
    let res = send(
        &w.app,
        Method::POST,
        "/itineraries",
        LINH,
        Some(example(None, "Riêng")),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    let path = format!(
        "/itineraries/{}",
        res.json["id"].as_str().unwrap_or_default()
    );
    let res = send(
        &w.app,
        Method::PUT,
        &path,
        LINH,
        Some(example(None, "Riêng, sửa")),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["version"], 2);
}

#[tokio::test]
async fn s3_2_version_is_an_integer_from_1() {
    let w = world().await;
    let path = saved_into_trip(&w).await;
    for bad in [
        json!(0),
        json!("1"),
        json!(1.5),
        json!(9_007_199_254_740_992_i64),
    ] {
        let mut body = example(Some(w.trip), "Sai");
        body["version"] = bad.clone();
        let res = send(&w.app, Method::PUT, &path, LINH, Some(body)).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(res.json["errors"][0]["pointer"], "/version", "{bad}");
    }
}

#[tokio::test]
async fn s4_5_a_member_does_not_move_it_out_of_the_trip() {
    let w = world().await;
    let path = saved_into_trip(&w).await;
    let res = send(
        &w.app,
        Method::PUT,
        &path,
        MINH,
        Some(example(None, "Ra khỏi nhóm")),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(res.json["errors"][0]["pointer"], "/tripId");
    let res = send(&w.app, Method::GET, &path, LINH, None).await;
    assert_eq!(res.json["tripId"], w.trip.to_string());
    assert_eq!(res.json["version"], 1);
}

#[tokio::test]
async fn s4_5_a_member_put_keeps_the_conversation() {
    let w = world().await;
    let path = saved_into_trip(&w).await;
    let mut body = with_version(example(Some(w.trip), "Của Minh"), 1);
    body["conversationId"] = json!(MINH_CHAT);
    let res = send(&w.app, Method::PUT, &path, MINH, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["conversationId"], LINH_CHAT.to_string());
}

#[tokio::test]
async fn s4_5_someone_outside_the_trip_gets_404() {
    let w = world().await;
    let path = saved_into_trip(&w).await;
    let body = with_version(example(Some(w.trip), "Của Khoa"), 1);
    let res = send(&w.app, Method::PUT, &path, KHOA, Some(body)).await;
    assert_problem(&res, ProblemType::ItineraryNotFound);
}

// ---------- 4.6 ----------

#[tokio::test]
async fn s4_6_only_the_saver_deletes_it() {
    let w = world().await;
    let path = saved_into_trip(&w).await;
    let res = send(&w.app, Method::DELETE, &path, MINH, None).await;
    assert_problem(&res, ProblemType::ItineraryNotFound);
    let res = send(&w.app, Method::DELETE, &path, LINH, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.json);
}
