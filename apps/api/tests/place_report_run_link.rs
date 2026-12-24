//! A place report filed from an itinerary reaches the agent run that built it, following
//! docs/contract/admin.md (4.3 "Báo từ một lịch", AdminPlaceReport, 5.11 `?conversationId=`).
//! Profiles, places, itineraries and reports live in memory and tokens are checked against a
//! fixed secret: no network, no database, no LLM.

use std::{
    collections::HashMap,
    io::Write,
    sync::{Arc, Mutex, OnceLock},
};

use atp_api::{
    AppState,
    admin::store::InMemoryAdminStore,
    agent::{
        model::{MenuItem, Place, TravelTime},
        store::InMemoryPlaceStore,
    },
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    companions::store::InMemoryCompanionStore,
    config::Config,
    db::Db,
    itineraries::store::InMemoryItineraryStore,
    logging::JsonLayer,
    posts::memory::InMemoryPostStore,
    problem::{ProblemType, TYPE_BASE},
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
use tracing_subscriber::layer::SubscriberExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "place-report-run-link-test-secret-not-a-real-one";
const ADMIN: Uuid = Uuid::from_u128(0xad00_0000_0000_4000_8000_0000_0000_0001);
/// Saves the agent itinerary.
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
/// Cannot read LINH's itinerary.
const KHOA: Uuid = Uuid::from_u128(0x2222_3333_4444_4555_8666_7777_8888_9999);
/// LINH's agent conversation, which built the itinerary.
const CHAT: Uuid = Uuid::from_u128(0x5b1f_8f0e_2c6a_4d7e_9a43_0f6c_2d1e_8b77);

fn place(id: &str) -> Place {
    let hours: HashMap<String, Vec<Vec<String>>> =
        ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
            .into_iter()
            .map(|d| (d.to_string(), vec![vec!["08:00".into(), "22:00".into()]]))
            .collect();
    Place {
        id: id.into(),
        name: id.into(),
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
        places: vec![place("p001"), place("p002")],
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

struct World {
    app: Router,
    /// LINH's agent itinerary, with `p001` as its only stop.
    itinerary: String,
    /// The api's JSON lines on this test's thread. Every test installs it before its first
    /// request: `tracing` caches whether a line is wanted where it is first reached, and a test
    /// thread without a subscriber could cache "never" for a line another test reads.
    logs: Captured,
    _guard: tracing::subscriber::DefaultGuard,
}

async fn world() -> World {
    let (logs, guard) = capture();
    let posts = InMemoryPostStore::default();
    posts.insert_profile(ADMIN, "Quản trị", false);
    posts.set_admin(ADMIN, true);
    posts.insert_profile(LINH, "Linh", false);
    posts.insert_profile(KHOA, "Khoa", false);
    posts.insert_place("p001", "Quán Một", "cafe", "Quận 1");
    posts.insert_place("p002", "Quán Hai", "cafe", "Quận 1");
    let posts = Arc::new(posts);
    let companions = Arc::new(InMemoryCompanionStore::default());
    let itineraries = Arc::new(InMemoryItineraryStore::default());
    for user in [LINH, KHOA] {
        itineraries.insert_account(user);
    }
    itineraries.insert_conversation(LINH, CHAT);
    let state = AppState::new(Db::disabled())
        .with_posts(posts.clone())
        .with_companions(companions.clone())
        .with_admin(Arc::new(InMemoryAdminStore::new(posts, companions)))
        .with_itineraries(itineraries)
        .with_places(Arc::new(places()))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    let config = Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    };
    let app = build_app(&config, state);
    let res = send(
        &app,
        Method::POST,
        "/itineraries",
        LINH,
        Some(json!({
            "title": "Cà phê sáng",
            "source": "agent",
            "conversationId": CHAT,
            "request": { "day": "2026-12-12", "start": "08:00", "end": "21:00", "people": 1,
                         "budgetPerPersonVnd": 500000, "interests": [] },
            "stops": [
                { "placeId": "p001", "start": "09:00", "end": "10:00",
                  "items": [{ "itemId": "p001-a", "quantity": 1 }] },
            ],
        })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["conversationId"], CHAT.to_string());
    World {
        itinerary: res.json["id"].as_str().unwrap().to_string(),
        app,
        logs,
        _guard: guard,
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
        .header("authorization", format!("Bearer {}", token(user)));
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

async fn report(w: &World, user: Uuid, place: &str, body: Value) -> Res {
    send(
        &w.app,
        Method::POST,
        &format!("/places/{place}/reports"),
        user,
        Some(body),
    )
    .await
}

async fn reports(w: &World, query: &str) -> Res {
    send(
        &w.app,
        Method::GET,
        &format!("/admin/place-reports{query}"),
        ADMIN,
        None,
    )
    .await
}

fn listed(res: &Res) -> Vec<Value> {
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    res.json["reports"].as_array().unwrap().clone()
}

/// Status and title of `slug` from the contract's table of section 2, not from the code.
fn contract_row(slug: &str) -> (u16, String) {
    static TABLE: OnceLock<Vec<(String, u16, String)>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/contract/admin.md");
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

fn assert_pointer(res: &Res, pointer: &str) {
    assert_problem(res, ProblemType::Validation);
    assert_eq!(res.json["errors"][0]["pointer"], pointer, "{}", res.json);
}

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn capture() -> (Captured, tracing::subscriber::DefaultGuard) {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::registry().with(JsonLayer::new(move || writer.clone()));
    (captured, tracing::subscriber::set_default(subscriber))
}

// ---------- 4.3 "Báo từ một lịch" ----------

#[tokio::test]
async fn s4_3_a_report_from_an_itinerary_stores_its_conversation() {
    let w = world().await;
    let logs = &w.logs;
    let res = report(
        &w,
        LINH,
        "p001",
        json!({ "reason": "too_far", "itineraryId": w.itinerary }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    let report_id = res.json["id"].as_str().unwrap().to_string();

    let list = listed(&reports(&w, "").await);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["itineraryId"], w.itinerary);
    assert_eq!(list[0]["conversationId"], CHAT.to_string());
    assert_eq!(list[0]["reason"], "too_far");

    let text = String::from_utf8_lossy(&logs.0.lock().unwrap()).to_string();
    let line: Value = text
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|l| l["message"] == "place report filed")
        .expect("a log line");
    assert_eq!(line["fields"]["report_id"], report_id);
    assert_eq!(line["fields"]["place_id"], "p001");
    assert_eq!(line["fields"]["reason"], "too_far");
    assert_eq!(line["fields"]["itinerary_id"], w.itinerary);
    assert_eq!(line["fields"]["conversation_id"], CHAT.to_string());
}

#[tokio::test]
async fn s4_3_a_report_from_the_place_page_has_no_link() {
    let w = world().await;
    let res = report(&w, LINH, "p001", json!({ "reason": "not_a_good_fit" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    let list = listed(&reports(&w, "").await);
    assert_eq!(list[0]["itineraryId"], Value::Null);
    assert_eq!(list[0]["conversationId"], Value::Null);
}

#[tokio::test]
async fn s4_3_an_itinerary_the_caller_cannot_read_is_400_and_nothing_is_stored() {
    let w = world().await;
    let res = report(
        &w,
        KHOA,
        "p001",
        json!({ "reason": "closed", "itineraryId": w.itinerary }),
    )
    .await;
    assert_pointer(&res, "/itineraryId");
    let res = report(
        &w,
        LINH,
        "p001",
        json!({ "reason": "closed", "itineraryId": Uuid::new_v4() }),
    )
    .await;
    assert_pointer(&res, "/itineraryId");
    assert!(listed(&reports(&w, "").await).is_empty());
}

#[tokio::test]
async fn s4_3_a_place_that_is_not_a_stop_is_400() {
    let w = world().await;
    let res = report(
        &w,
        LINH,
        "p002",
        json!({ "reason": "closed", "itineraryId": w.itinerary }),
    )
    .await;
    assert_pointer(&res, "/itineraryId");
}

#[tokio::test]
async fn s4_3_the_link_is_checked_after_the_path_id_and_before_the_place_lookup() {
    let w = world().await;
    let body = json!({ "reason": "closed", "itineraryId": w.itinerary });
    let res = report(&w, LINH, "not%20an%20id", body.clone()).await;
    assert_problem(&res, ProblemType::PlaceNotFound);
    let res = report(&w, LINH, "p999", body).await;
    assert_pointer(&res, "/itineraryId");
}

#[tokio::test]
async fn s4_3_itinerary_id_is_null_or_a_uuid() {
    let w = world().await;
    for bad in [
        json!("abc"),
        json!(1),
        json!(format!("{{{}}}", Uuid::new_v4())),
    ] {
        let res = report(
            &w,
            LINH,
            "p001",
            json!({ "reason": "closed", "itineraryId": bad }),
        )
        .await;
        assert_pointer(&res, "/itineraryId");
    }
    let res = report(
        &w,
        LINH,
        "p001",
        json!({ "reason": "closed", "itineraryId": null }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
}

#[tokio::test]
async fn s4_3_reporting_again_without_an_itinerary_keeps_the_link() {
    let w = world().await;
    let linked = json!({ "reason": "wrong_hours", "itineraryId": w.itinerary });
    let first = report(&w, LINH, "p001", linked).await;
    let again = report(&w, LINH, "p001", json!({ "reason": "wrong_hours" })).await;
    assert_eq!(again.json["id"], first.json["id"], "the same open report");
    let list = listed(&reports(&w, "").await);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["itineraryId"], w.itinerary);
    assert_eq!(list[0]["conversationId"], CHAT.to_string());
}

// ---------- 5.11 `?conversationId=` ----------

#[tokio::test]
async fn s5_11_a_conversation_lists_its_reports_of_every_status() {
    let w = world().await;
    let linked = report(
        &w,
        LINH,
        "p001",
        json!({ "reason": "closed", "itineraryId": w.itinerary }),
    )
    .await;
    report(&w, LINH, "p001", json!({ "reason": "wrong_price" })).await;
    let id = linked.json["id"].as_str().unwrap();
    let res = send(
        &w.app,
        Method::POST,
        &format!("/admin/place-reports/{id}/review"),
        ADMIN,
        Some(json!({ "decision": "resolve" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);

    let query = format!("?conversationId={CHAT}");
    let list = listed(&reports(&w, &query).await);
    assert_eq!(list.len(), 1, "only the linked one, resolved too");
    assert_eq!(list[0]["id"], id);
    assert_eq!(list[0]["status"], "resolved");

    let open = listed(&reports(&w, &format!("{query}&status=open")).await);
    assert!(open.is_empty());
    let other = listed(&reports(&w, &format!("?conversationId={}", Uuid::new_v4())).await);
    assert!(other.is_empty());
    assert_eq!(
        listed(&reports(&w, "").await).len(),
        1,
        "open only, as before"
    );
}

#[tokio::test]
async fn s5_11_conversation_id_must_be_a_uuid() {
    let w = world().await;
    let res = reports(&w, "?conversationId=abc").await;
    assert_pointer(&res, "?conversationId");
    let res = send(
        &w.app,
        Method::GET,
        &format!("/admin/place-reports?conversationId={CHAT}"),
        LINH,
        None,
    )
    .await;
    assert_problem(&res, ProblemType::NotAdmin);
}
