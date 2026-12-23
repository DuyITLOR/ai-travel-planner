//! Contract tests for saving an itinerary into a group, following docs/contract/itineraries.md
//! (section 3.2 "Lưu vào nhóm", 4.2, 4.4–4.7). Section numbers in the test names point at that
//! file. Itineraries, trips and place data live in memory and tokens are checked against a
//! fixed secret: these tests reach no network.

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
        model::{NewTrip, TripPatch},
        store::{InMemoryTripStore, TripStore},
    },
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

const SECRET: &str = "itineraries-in-trips-test-secret-not-a-real-one";
/// Creates the trip.
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
/// Joins it.
const MINH: Uuid = Uuid::from_u128(0x0b7e_1d2c_1111_4222_8333_9444_5555_6666);
/// Never joins.
const KHOA: Uuid = Uuid::from_u128(0x0c7e_1d2c_1111_4222_8333_9444_5555_7777);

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

fn item(place: &str, id: &str, price: i64) -> MenuItem {
    MenuItem {
        item_id: id.into(),
        place_id: place.into(),
        name: id.into(),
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

/// 105 000 đ a person: two of `p001-a` and one `p002-a`. The client says one person.
fn example(trip: Option<Uuid>) -> Value {
    json!({
        "title": "Cà phê cả nhóm",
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
    trips: Arc<InMemoryTripStore>,
    itineraries: Arc<InMemoryItineraryStore>,
    trip: Uuid,
}

/// LINH's trip with `budget`, which MINH joined; KHOA is in no trip.
async fn world(budget: i64) -> World {
    let trips = Arc::new(InMemoryTripStore::default());
    let itineraries = Arc::new(InMemoryItineraryStore::default());
    for (user, name) in [(LINH, "Linh"), (MINH, "Minh"), (KHOA, "Khoa")] {
        trips.insert_account(user, name);
        itineraries.insert_account(user);
    }
    let created = trips
        .create(
            LINH,
            NewTrip {
                name: "Cuối tuần".into(),
                budget_vnd: budget,
            },
        )
        .await
        .unwrap();
    let token = created.invite.expect("a new trip has an invite").token;
    trips.join(MINH, token).await.unwrap();
    // The itinerary store sees the same members `trip_members` would hold.
    itineraries.insert_trip_member(created.id, LINH);
    itineraries.insert_trip_member(created.id, MINH);
    let state = AppState::new(Db::disabled())
        .with_itineraries(itineraries.clone())
        .with_trips(trips.clone())
        .with_places(Arc::new(places()))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    let config = Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    };
    World {
        app: build_app(&config, state),
        trips,
        itineraries,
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

// ---------- request helper ----------

struct Res {
    status: StatusCode,
    headers: HeaderMap,
    json: Value,
}

async fn send(app: &Router, method: Method, path: &str, user: Uuid, body: Option<Value>) -> Res {
    send_keyed(app, method, path, user, body, None).await
}

/// `send`, with an `Idempotency-Key` header when `key` is given.
async fn send_keyed(
    app: &Router,
    method: Method,
    path: &str,
    user: Uuid,
    body: Option<Value>,
    key: Option<&str>,
) -> Res {
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {}", token(user)));
    if let Some(key) = key {
        b = b.header("idempotency-key", key);
    }
    let body = match body {
        Some(v) => {
            b = b.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let res = app.clone().oneshot(b.body(body).unwrap()).await.unwrap();
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Res {
        status: parts.status,
        headers: parts.headers,
        json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

/// `POST /itineraries` as the web sends it: with a fresh `Idempotency-Key`, which section 4.2
/// requires whenever the body has a `tripId`.
async fn save(w: &World, user: Uuid, body: Value) -> Res {
    let key = Uuid::new_v4().to_string();
    save_with_key(w, user, body, Some(&key)).await
}

/// `POST /itineraries` with exactly the `Idempotency-Key` given, or none.
async fn save_with_key(w: &World, user: Uuid, body: Value, key: Option<&str>) -> Res {
    send_keyed(&w.app, Method::POST, "/itineraries", user, Some(body), key).await
}

/// Saves `example` into the trip as LINH and returns its id.
async fn saved_into_trip(w: &World) -> String {
    let res = save(w, LINH, example(Some(w.trip))).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    res.json["id"].as_str().unwrap().to_string()
}

/// Status and title of `slug` from the contract's table of section 2, not from the code.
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

fn assert_problem(res: &Res, kind: ProblemType) {
    let slug = kind.slug();
    let (status, title) = contract_row(slug);
    assert_eq!(res.status.as_u16(), status, "{slug}: {}", res.json);
    assert_eq!(res.headers["content-type"], "application/problem+json");
    assert_eq!(res.json["type"], format!("{TYPE_BASE}{slug}"));
    assert_eq!(res.json["title"], title.as_str());
}

fn rules(res: &Res) -> Vec<String> {
    res.json["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["rule"].as_str().unwrap().to_string())
        .collect()
}

// ---------- section 3.2: the field ----------

#[tokio::test]
async fn s3_2_trip_id_is_null_or_a_uuid() {
    let w = world(10_000_000).await;
    let mut body = example(None);
    body["tripId"] = json!("nhom-cua-toi");
    let res = save(&w, LINH, body).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(res.json["errors"][0]["pointer"], "/tripId");

    let res = save(&w, LINH, example(None)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["tripId"], Value::Null);
    assert_eq!(res.json["request"]["people"], 1);
}

// ---------- section 3.2 "Lưu vào nhóm", 4.2 ----------

#[tokio::test]
async fn s3_2_only_a_member_saves_into_a_trip() {
    let w = world(10_000_000).await;
    let res = save(&w, KHOA, example(Some(w.trip))).await;
    assert_problem(&res, ProblemType::TripNotFound);
    let res = save(&w, LINH, example(Some(Uuid::new_v4()))).await;
    assert_problem(&res, ProblemType::TripNotFound);
    assert!(w.itineraries.is_empty(), "nothing was saved");
}

#[tokio::test]
async fn s3_2_the_group_total_is_checked_for_every_member() {
    // 105 000 đ a person for 2 members is 210 000 đ: over a 150 000 đ total, although the
    // client said one person.
    let w = world(150_000).await;
    let res = save(&w, MINH, example(Some(w.trip))).await;
    assert_problem(&res, ProblemType::PlanRejected);
    assert!(
        rules(&res).contains(&"over-group-budget".to_string()),
        "{}",
        res.json
    );
    assert!(
        w.itineraries.is_empty(),
        "a rejected itinerary never reaches the group"
    );
}

#[tokio::test]
async fn s3_2_the_lowest_cap_binds_every_member() {
    let w = world(10_000_000).await;
    w.trips
        .set_cap(MINH, w.trip, MINH, Some(100_000))
        .await
        .unwrap();
    // LINH set no cap, but MINH's 100 000 đ binds the itinerary LINH saves.
    let res = save(&w, LINH, example(Some(w.trip))).await;
    assert_problem(&res, ProblemType::PlanRejected);
    assert!(
        rules(&res).contains(&"over-budget".to_string()),
        "{}",
        res.json
    );
    assert!(w.itineraries.is_empty());
}

/// PA#4 human gate: a schedule the agent made and the user then changed is validated again at
/// Save. The body says `source: agent`, which buys nothing: the edit that breaks the lowest cap
/// is refused and nothing reaches the group; the same schedule within the cap is saved.
#[tokio::test]
async fn pa4_an_agent_schedule_edited_by_the_user_is_validated_again_at_save() {
    let w = world(10_000_000).await;
    w.trips
        .set_cap(MINH, w.trip, MINH, Some(100_000))
        .await
        .unwrap();
    // As the agent left it: 95 000 đ a person (one of p001-a, one of p002-a), within 100 000 đ.
    let mut agent = example(Some(w.trip));
    agent["source"] = json!("agent");
    agent["stops"][0]["items"][0]["quantity"] = json!(1);
    // The user raised p001-a to 2 in review: 105 000 đ a person, over MINH's cap.
    let mut edited = agent.clone();
    edited["stops"][0]["items"][0]["quantity"] = json!(2);

    let res = save(&w, LINH, edited).await;
    assert_problem(&res, ProblemType::PlanRejected);
    assert!(
        rules(&res).contains(&"over-budget".to_string()),
        "{}",
        res.json
    );
    assert!(w.itineraries.is_empty(), "the edit never reached the group");

    let res = save(&w, LINH, agent).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["source"], "agent");
}

#[tokio::test]
async fn s3_2_a_saved_trip_itinerary_carries_the_group_limits() {
    let w = world(1_000_000).await;
    let res = save(&w, LINH, example(Some(w.trip))).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["tripId"], w.trip.to_string());
    assert_eq!(res.json["mine"], true);
    assert_eq!(res.json["request"]["people"], 2, "the group's size");
    assert_eq!(res.json["request"]["groupBudgetVnd"], 1_000_000);
    assert_eq!(res.json["cost"]["totalVnd"], 210_000);
    assert_eq!(res.json["complete"], true);
}

// ---------- 4.4 ----------

#[tokio::test]
async fn s4_4_members_read_a_trip_itinerary_and_outsiders_do_not() {
    let w = world(1_000_000).await;
    let id = saved_into_trip(&w).await;
    let path = format!("/itineraries/{id}");

    let res = send(&w.app, Method::GET, &path, MINH, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["mine"], false);
    assert_eq!(res.json["tripId"], w.trip.to_string());

    let res = send(&w.app, Method::GET, &path, KHOA, None).await;
    assert_problem(&res, ProblemType::ItineraryNotFound);
}

#[tokio::test]
async fn s4_4_a_private_itinerary_stays_private_to_members() {
    let w = world(1_000_000).await;
    let res = save(&w, LINH, example(None)).await;
    let id = res.json["id"].as_str().unwrap().to_string();
    let res = send(
        &w.app,
        Method::GET,
        &format!("/itineraries/{id}"),
        MINH,
        None,
    )
    .await;
    assert_problem(&res, ProblemType::ItineraryNotFound);
}

#[tokio::test]
async fn s3_2_trip_change_is_plan_change() {
    let w = world(1_000_000).await;
    let id = saved_into_trip(&w).await;
    w.trips
        .update(
            LINH,
            w.trip,
            TripPatch {
                name: None,
                budget_vnd: Some(150_000),
            },
        )
        .await
        .unwrap();
    let res = send(
        &w.app,
        Method::GET,
        &format!("/itineraries/{id}"),
        MINH,
        None,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["complete"], false);
    assert!(
        rules(&res).contains(&"over-group-budget".to_string()),
        "{}",
        res.json
    );
}

// ---------- 4.5, 4.6 ----------

#[tokio::test]
async fn s4_5_a_member_who_did_not_save_it_replaces_it() {
    let w = world(1_000_000).await;
    let id = saved_into_trip(&w).await;
    let path = format!("/itineraries/{id}");

    let mut body = example(Some(w.trip));
    body["title"] = json!("Của Minh");
    // The version MINH read: a group itinerary is never saved without one (section 4.5).
    body["version"] = json!(1);
    let res = send(&w.app, Method::PUT, &path, MINH, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);

    let res = send(&w.app, Method::GET, &path, LINH, None).await;
    assert_eq!(res.json["title"], "Của Minh");
    assert_eq!(res.json["mine"], true, "the saver stays the saver");
}

#[tokio::test]
async fn s4_6_a_member_who_did_not_save_it_does_not_delete_it() {
    let w = world(1_000_000).await;
    let id = saved_into_trip(&w).await;
    let path = format!("/itineraries/{id}");

    let res = send(&w.app, Method::DELETE, &path, MINH, None).await;
    assert_problem(&res, ProblemType::ItineraryNotFound);

    let res = send(&w.app, Method::GET, &path, LINH, None).await;
    assert_eq!(res.json["title"], "Cà phê cả nhóm", "unchanged");
}

#[tokio::test]
async fn s4_5_a_put_without_trip_id_takes_it_out_of_the_trip() {
    let w = world(1_000_000).await;
    let id = saved_into_trip(&w).await;
    let path = format!("/itineraries/{id}");
    let mut body = example(None);
    body["version"] = json!(1);
    let res = send(&w.app, Method::PUT, &path, LINH, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["tripId"], Value::Null);
    let res = send(&w.app, Method::GET, &path, MINH, None).await;
    assert_problem(&res, ProblemType::ItineraryNotFound);
}

#[tokio::test]
async fn s4_5_a_put_into_a_trip_runs_the_rules_with_its_limits() {
    let w = world(150_000).await;
    let res = save(&w, LINH, example(None)).await;
    let id = res.json["id"].as_str().unwrap().to_string();
    let path = format!("/itineraries/{id}");
    let res = send(
        &w.app,
        Method::PUT,
        &path,
        LINH,
        Some(example(Some(w.trip))),
    )
    .await;
    assert_problem(&res, ProblemType::PlanRejected);
    let res = send(&w.app, Method::GET, &path, LINH, None).await;
    assert_eq!(
        res.json["tripId"],
        Value::Null,
        "the saved one stays as it was"
    );
}

// ---------- 4.7 ----------

#[tokio::test]
async fn s4_7_members_list_the_itineraries_of_their_trip() {
    let w = world(1_000_000).await;
    let id = saved_into_trip(&w).await;
    save(&w, LINH, example(None)).await;
    let path = format!("/trips/{}/itineraries", w.trip);

    let res = send(&w.app, Method::GET, &path, MINH, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    let list = res.json["itineraries"].as_array().unwrap();
    assert_eq!(list.len(), 1, "only the one saved into the trip");
    assert_eq!(list[0]["id"], id.as_str());
    assert_eq!(list[0]["tripId"], w.trip.to_string());

    let res = send(&w.app, Method::GET, &path, KHOA, None).await;
    assert_problem(&res, ProblemType::TripNotFound);
}

#[tokio::test]
async fn s4_7_a_malformed_or_unknown_trip_is_trip_not_found() {
    let w = world(1_000_000).await;
    for path in [
        "/trips/not-a-uuid/itineraries".to_string(),
        format!("/trips/{}/itineraries", Uuid::new_v4()),
    ] {
        let res = send(&w.app, Method::GET, &path, LINH, None).await;
        assert_problem(&res, ProblemType::TripNotFound);
    }
}

#[tokio::test]
async fn s4_7_other_methods_are_405_with_allow() {
    let w = world(1_000_000).await;
    let path = format!("/trips/{}/itineraries", w.trip);
    let res = send(&w.app, Method::POST, &path, LINH, Some(json!({}))).await;
    assert_problem(&res, ProblemType::MethodNotAllowed);
    assert_eq!(res.headers["allow"], "GET, HEAD");
}

// ---------- section 4.2: Idempotency-Key, the trip first ----------

#[tokio::test]
async fn s4_2_a_member_who_left_cannot_replay_a_save_into_the_trip() {
    let w = world(1_000_000).await;
    let body = example(Some(w.trip));
    let keyed = |user: Uuid| {
        Request::builder()
            .method(Method::POST)
            .uri("/itineraries")
            .header("authorization", format!("Bearer {}", token(user)))
            .header("content-type", "application/json")
            .header("idempotency-key", "minh-save-1")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let first = w.app.clone().oneshot(keyed(MINH)).await.unwrap();
    assert_eq!(first.status(), StatusCode::CREATED);
    w.trips.remove_member(w.trip, MINH);
    let res = w.app.clone().oneshot(keyed(MINH)).await.unwrap();
    // Step 7 before the replay: a stored response is never handed to someone outside the trip.
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let (parts, bytes) = res.into_parts();
    let bytes = bytes.collect().await.unwrap().to_bytes();
    let problem: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(
        problem["type"]
            .as_str()
            .unwrap()
            .ends_with("/trip-not-found")
    );
    assert!(parts.headers.get("idempotent-replayed").is_none());
}

// ---------- section 4.2 / step 6: a save into a trip needs an Idempotency-Key ----------

#[tokio::test]
async fn s4_2_a_save_into_a_trip_without_a_key_is_400_and_saves_nothing() {
    let w = world(1_000_000).await;
    for user in [LINH, MINH] {
        let res = save_with_key(&w, user, example(Some(w.trip)), None).await;
        assert_problem(&res, ProblemType::IdempotencyKeyMissing);
    }
    assert!(
        w.itineraries.is_empty(),
        "a keyless save never reaches the group"
    );
}

#[tokio::test]
async fn s4_2_the_same_save_into_a_trip_sent_twice_without_a_key_makes_no_itinerary() {
    let w = world(1_000_000).await;
    let first = save_with_key(&w, LINH, example(Some(w.trip)), None).await;
    let again = save_with_key(&w, LINH, example(Some(w.trip)), None).await;
    assert_problem(&first, ProblemType::IdempotencyKeyMissing);
    assert_problem(&again, ProblemType::IdempotencyKeyMissing);
    let res = send(
        &w.app,
        Method::GET,
        &format!("/trips/{}/itineraries", w.trip),
        MINH,
        None,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["itineraries"], json!([]));
}

#[tokio::test]
async fn s4_6_the_missing_key_is_checked_before_the_trip() {
    // Step 6 looks at the request only: someone outside the trip, or a trip that does not
    // exist, gets the 400 before step 7 asks whether the trip is the caller's.
    let w = world(1_000_000).await;
    let res = save_with_key(&w, KHOA, example(Some(w.trip)), None).await;
    assert_problem(&res, ProblemType::IdempotencyKeyMissing);
    let res = save_with_key(&w, LINH, example(Some(Uuid::new_v4())), None).await;
    assert_problem(&res, ProblemType::IdempotencyKeyMissing);
    assert!(w.itineraries.is_empty());
}

#[tokio::test]
async fn s4_6_the_fields_are_checked_before_the_missing_key() {
    let w = world(1_000_000).await;
    let mut body = example(Some(w.trip));
    body["title"] = json!("");
    let res = save_with_key(&w, LINH, body, None).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(res.json["errors"][0]["pointer"], "/title");
}

#[tokio::test]
async fn s4_2_a_save_into_a_trip_with_a_key_is_201_and_saved_once() {
    let w = world(1_000_000).await;
    let first = save_with_key(&w, LINH, example(Some(w.trip)), Some("linh-save-1")).await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.json);
    assert_eq!(first.json["tripId"], w.trip.to_string());
    assert!(first.headers.get("idempotent-replayed").is_none());

    let again = save_with_key(&w, LINH, example(Some(w.trip)), Some("linh-save-1")).await;
    assert_eq!(again.status, StatusCode::CREATED, "{}", again.json);
    assert_eq!(again.headers["idempotent-replayed"], "true");
    assert_eq!(again.json["id"], first.json["id"]);
    assert_eq!(w.itineraries.len(), 1, "one itinerary in the group");
}

#[tokio::test]
async fn s4_2_a_personal_save_needs_no_key() {
    let w = world(1_000_000).await;
    // `tripId` null, and `tripId` absent: both are a personal plan.
    let mut absent = example(None);
    absent.as_object_mut().unwrap().remove("tripId");
    for body in [example(None), absent] {
        let res = save_with_key(&w, LINH, body, None).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
        assert_eq!(res.json["tripId"], Value::Null);
    }
    assert_eq!(w.itineraries.len(), 2, "without a key each save is new");
}
