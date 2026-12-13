//! Contract tests for `GET /directions`, following docs/contract/directions.md. Section numbers
//! in the test names point at that file. Routes come from a `FixedRouteSource` returning raw
//! OSRM bodies, coordinates from `InMemoryPlaceCoords`, and tokens are checked against a fixed
//! secret: these tests reach no network.

use std::sync::{Arc, Mutex, OnceLock};

use atp_api::{
    AppState,
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    config::Config,
    db::Db,
    directions::{
        source::{FixedRouteSource, SourceError},
        store::InMemoryPlaceCoords,
    },
    problem::{ProblemType, TYPE_BASE},
    weather::Clock,
};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Request, StatusCode},
};
use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "directions-contract-test-secret-not-a-real-one";

const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);

fn coords() -> InMemoryPlaceCoords {
    InMemoryPlaceCoords::default()
        .with("p001", 10.77965, 106.69921)
        .with("p004", 10.77711, 106.69523)
        .with("p010", 10.7626, 106.6822)
}

/// OSRM's answer for a route through three points, as `overview=full&geometries=geojson` sends it.
fn osrm_ok() -> Vec<u8> {
    json!({
        "code": "Ok",
        "routes": [{
            "geometry": {
                "type": "LineString",
                "coordinates": [[106.69921, 10.77965], [106.69874, 10.77901], [106.69523, 10.77711]]
            },
            "legs": [{ "distance": 2615.2, "duration": 420.1, "steps": [], "summary": "" }],
            "distance": 5230.4,
            "duration": 839.6,
            "weight_name": "routability",
            "weight": 839.6
        }],
        "waypoints": []
    })
    .to_string()
    .into_bytes()
}

fn start() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 12, 3, 0, 0).unwrap()
}

/// A clock the test moves, starting at `start()`.
struct TestClock(Arc<Mutex<DateTime<Utc>>>);

impl TestClock {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(start())))
    }
    fn clock(&self) -> Clock {
        let now = self.0.clone();
        Arc::new(move || *now.lock().unwrap())
    }
    fn advance(&self, by: TimeDelta) {
        *self.0.lock().unwrap() += by;
    }
}

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

fn app_at(source: Arc<FixedRouteSource>, coords: InMemoryPlaceCoords, clock: &TestClock) -> Router {
    let state = AppState::new(Db::disabled())
        .with_auth(JwtVerifier::new(Some(SECRET)))
        .with_directions(source, Arc::new(coords), clock.clock());
    build_app(&config(), state)
}

fn app_with(source: Arc<FixedRouteSource>) -> Router {
    app_at(source, coords(), &TestClock::new())
}

fn ok_source() -> Arc<FixedRouteSource> {
    Arc::new(FixedRouteSource::new(Ok(osrm_ok())))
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

// ---------- request helper ----------

struct Res {
    status: StatusCode,
    headers: HeaderMap,
    json: Value,
}

async fn send_as(app: &Router, method: &str, uri: &str, user: Option<Uuid>) -> Res {
    let mut b = Request::builder().method(method).uri(uri);
    if let Some(user) = user {
        b = b.header("authorization", format!("Bearer {}", token(user)));
    }
    let res = app
        .clone()
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Res {
        status: parts.status,
        headers: parts.headers,
        json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

async fn get(app: &Router, uri: &str) -> Res {
    send_as(app, "GET", uri, Some(LINH)).await
}

// ---------- the contract's problem table ----------

/// One row of the problem table in section 2 of the contract.
#[derive(Debug, Clone)]
struct Row {
    slug: String,
    status: u16,
    title: String,
}

/// The problem table of section 2, read from the contract file itself.
fn contract_table() -> &'static Vec<Row> {
    static TABLE: OnceLock<Vec<Row>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/contract/directions.md"
        );
        let doc = std::fs::read_to_string(path).expect("docs/contract/directions.md exists");
        doc.lines()
            .filter_map(|line| {
                let cells: Vec<&str> = line.split('|').map(str::trim).collect();
                // | `slug` | 503 | Title | When | Extra member |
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

/// Section 2: every problem has the same shape, `status`/`title` are the ones the **contract**
/// names for that slug, and the only extra member is `errors` on `validation`.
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
    assert_eq!(
        res.headers["content-type"], "application/problem+json",
        "content-type for {slug}"
    );
    assert_eq!(res.json["type"], format!("{TYPE_BASE}{slug}"));
    assert_eq!(res.json["title"], row.title.as_str());
    assert_eq!(res.json["status"], row.status);
    let detail = res.json["detail"].as_str().expect("detail is a string");
    assert!(!detail.is_empty());
    assert!(!detail.contains("http"), "detail must not carry a URL");
    let mut allowed = vec!["type", "title", "status", "detail"];
    if kind == ProblemType::Validation {
        allowed.push("errors");
    }
    for k in res.json.as_object().unwrap().keys() {
        assert!(allowed.contains(&k.as_str()), "{slug} must not carry `{k}`");
    }
}

fn assert_invalid_places(res: &Res) {
    assert_problem(res, ProblemType::Validation);
    let errors = res.json["errors"].as_array().expect("errors is a list");
    assert!(!errors.is_empty());
    assert_eq!(errors[0]["pointer"], "/places");
    assert!(errors[0]["detail"].as_str().is_some_and(|d| !d.is_empty()));
}

// ---------- section 2 ----------

#[test]
fn s2_problem_table_matches_the_code() {
    let mut in_doc: Vec<(String, u16, String)> = contract_table()
        .iter()
        .map(|r| (r.slug.clone(), r.status, r.title.clone()))
        .collect();
    let mut in_code: Vec<(String, u16, String)> = ProblemType::DIRECTIONS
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
async fn s2_503_directions_unavailable() {
    let no_route = json!({ "code": "NoRoute", "message": "Impossible route", "routes": [] })
        .to_string()
        .into_bytes();
    let too_many = {
        let points: Vec<[f64; 2]> = (0..5001).map(|_| [106.7, 10.77]).collect();
        json!({ "code": "Ok", "routes": [{ "distance": 1, "duration": 1,
            "geometry": { "coordinates": points } }] })
        .to_string()
        .into_bytes()
    };
    for (why, body) in [
        ("source fails", Err(SourceError("OSRM answered 502".into()))),
        ("body is not JSON", Ok(b"<html>Bad gateway</html>".to_vec())),
        (
            "no geometry",
            Ok(br#"{"code":"Ok","routes":[{"distance":1}]}"#.to_vec()),
        ),
        ("code NoRoute", Ok(no_route)),
        ("over 5000 points", Ok(too_many)),
    ] {
        let source = Arc::new(FixedRouteSource::new(body));
        let app = app_with(source.clone());
        let res = get(&app, "/directions?places=p001,p004").await;
        assert_problem(&res, ProblemType::DirectionsUnavailable);
        assert!(
            !res.json.to_string().contains("osrm"),
            "{why}: no OSRM text"
        );

        // A failure is not kept: the next request asks the source again, and gets the route.
        source.set_body(Ok(osrm_ok()));
        let res = get(&app, "/directions?places=p001,p004").await;
        assert_eq!(res.status, StatusCode::OK, "{why}");
        assert_eq!(source.calls(), 2, "{why}");
    }
}

#[tokio::test]
async fn s2_503_database_unavailable() {
    let source = ok_source();
    let down = InMemoryPlaceCoords {
        unavailable: true,
        ..coords()
    };
    let app = app_at(source.clone(), down, &TestClock::new());
    let res = get(&app, "/directions?places=p001,p004").await;
    assert_problem(&res, ProblemType::DatabaseUnavailable);
    assert_eq!(source.calls(), 0);
}

// ---------- section 4.1: the order of the checks ----------

#[tokio::test]
async fn s4_0_405_with_allow_for_post() {
    for method in ["POST", "PUT", "DELETE", "PATCH"] {
        let res = send_as(
            &app_with(ok_source()),
            method,
            "/directions?places=p001,p004",
            Some(LINH),
        )
        .await;
        assert_problem(&res, ProblemType::MethodNotAllowed);
        assert_eq!(res.headers["allow"], "GET, HEAD", "{method}");
    }
}

#[tokio::test]
async fn s4_0_405_comes_before_sign_in() {
    let res = send_as(&app_with(ok_source()), "POST", "/directions", None).await;
    assert_problem(&res, ProblemType::MethodNotAllowed);
}

#[tokio::test]
async fn s4_1_401_without_token() {
    let res = send_as(
        &app_with(ok_source()),
        "GET",
        "/directions?places=p001,p004",
        None,
    )
    .await;
    assert_problem(&res, ProblemType::Unauthenticated);
    assert_eq!(res.headers["www-authenticate"], "Bearer");
}

#[tokio::test]
async fn s4_1_401_with_a_bad_token() {
    let app = app_with(ok_source());
    let req = Request::builder()
        .uri("/directions?places=p001,p004")
        .header("authorization", "Bearer not-a-token")
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn s4_1_sign_in_comes_before_places() {
    let source = ok_source();
    let res = send_as(&app_with(source.clone()), "GET", "/directions", None).await;
    assert_problem(&res, ProblemType::Unauthenticated);
    assert_eq!(source.calls(), 0);
}

#[tokio::test]
async fn s4_2_400_when_places_missing() {
    let app = app_with(ok_source());
    for uri in ["/directions", "/directions?other=1", "/directions?places="] {
        assert_invalid_places(&get(&app, uri).await);
    }
}

#[tokio::test]
async fn s4_2_400_for_one_place() {
    assert_invalid_places(&get(&app_with(ok_source()), "/directions?places=p001").await);
}

#[tokio::test]
async fn s4_2_400_for_thirteen_places() {
    let ids: Vec<String> = (1..=13).map(|i| format!("p{i:03}")).collect();
    let uri = format!("/directions?places={}", ids.join(","));
    assert_invalid_places(&get(&app_with(ok_source()), &uri).await);
}

#[tokio::test]
async fn s4_2_twelve_places_are_allowed() {
    let ids: Vec<String> = (1..=12).map(|i| format!("p{i:03}")).collect();
    let all = ids.iter().fold(InMemoryPlaceCoords::default(), |c, id| {
        c.with(id, 10.77, 106.7)
    });
    let app = app_at(ok_source(), all, &TestClock::new());
    let res = get(&app, &format!("/directions?places={}", ids.join(","))).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
}

#[tokio::test]
async fn s4_2_400_for_a_bad_id_shape() {
    let app = app_with(ok_source());
    for places in [
        "p001,P004",
        "p001,p04",
        "p001,p0004",
        "p001,,p004",
        "p001,%20p004",
        "p001,x",
    ] {
        let res = get(&app, &format!("/directions?places={places}")).await;
        assert_invalid_places(&res);
    }
}

#[tokio::test]
async fn s4_2_400_for_the_same_place_twice_in_a_row() {
    assert_invalid_places(&get(&app_with(ok_source()), "/directions?places=p001,p001").await);
}

#[tokio::test]
async fn s4_2_a_place_may_come_back_after_another() {
    let res = get(&app_with(ok_source()), "/directions?places=p001,p004,p001").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
}

#[tokio::test]
async fn s4_2_400_comes_before_the_place_lookup() {
    let source = ok_source();
    let down = InMemoryPlaceCoords {
        unavailable: true,
        ..coords()
    };
    let app = app_at(source, down, &TestClock::new());
    assert_invalid_places(&get(&app, "/directions?places=p001").await);
}

#[tokio::test]
async fn s4_2_commas_may_be_encoded_and_the_first_places_wins() {
    let app = app_with(ok_source());
    let res = get(&app, "/directions?x=1&places=p001%2Cp004&places=p999").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["places"], json!(["p001", "p004"]));
}

#[tokio::test]
async fn s4_3_404_for_an_unknown_place() {
    let res = get(&app_with(ok_source()), "/directions?places=p001,p999").await;
    assert_problem(&res, ProblemType::PlaceNotFound);
    assert!(res.json["detail"].as_str().unwrap().contains("p999"));
}

#[tokio::test]
async fn s4_3_the_places_are_checked_before_osrm_is_asked() {
    let source = ok_source();
    let res = get(&app_with(source.clone()), "/directions?places=p999,p001").await;
    assert_problem(&res, ProblemType::PlaceNotFound);
    assert_eq!(source.calls(), 0);
}

#[tokio::test]
async fn s4_4_200_shape() {
    let source = ok_source();
    let res = get(
        &app_with(source.clone()),
        "/directions?places=p001,p004,p010",
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.headers["content-type"], "application/json");
    assert_eq!(res.json["places"], json!(["p001", "p004", "p010"]));
    assert_eq!(res.json["distanceM"], json!(5230));
    assert_eq!(res.json["durationS"], json!(840));
    assert!(res.json["distanceM"].is_i64() && res.json["durationS"].is_i64());
    let coordinates = res.json["coordinates"].as_array().expect("a list");
    assert_eq!(coordinates.len(), 3);
    for pair in coordinates {
        let [lon, lat] = pair.as_array().unwrap().as_slice() else {
            panic!("a pair: {pair}");
        };
        let (lon, lat) = (lon.as_f64().unwrap(), lat.as_f64().unwrap());
        assert!((-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat));
        assert!(
            lon > 100.0 && lat < 20.0,
            "[lon, lat], not [lat, lon]: {pair}"
        );
    }
    // OSRM was asked with each place's (lon, lat), in the request's order.
    assert_eq!(
        source.last_coords(),
        vec![
            (106.69921, 10.77965),
            (106.69523, 10.77711),
            (106.6822, 10.7626)
        ]
    );
}

#[tokio::test]
async fn s4_4_head_has_the_status_and_no_body() {
    let res = send_as(
        &app_with(ok_source()),
        "HEAD",
        "/directions?places=p001,p004",
        Some(LINH),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.json, Value::Null);
}

#[tokio::test]
async fn s4_4_second_call_is_served_from_cache() {
    let source = ok_source();
    let app = app_with(source.clone());
    let first = get(&app, "/directions?places=p001,p004").await;
    source.set_body(Err(SourceError("down".into())));
    let second = get(&app, "/directions?places=p001,p004").await;
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(first.json, second.json);
    assert_eq!(source.calls(), 1);

    // Another order is another route.
    source.set_body(Ok(osrm_ok()));
    assert_eq!(
        get(&app, "/directions?places=p004,p001").await.status,
        StatusCode::OK
    );
    assert_eq!(source.calls(), 2);
}

#[tokio::test]
async fn s4_4_cache_expires_after_seven_days() {
    let source = ok_source();
    let clock = TestClock::new();
    let app = app_at(source.clone(), coords(), &clock);
    assert_eq!(
        get(&app, "/directions?places=p001,p004").await.status,
        StatusCode::OK
    );
    clock.advance(TimeDelta::days(7) - TimeDelta::seconds(1));
    assert_eq!(
        get(&app, "/directions?places=p001,p004").await.status,
        StatusCode::OK
    );
    assert_eq!(source.calls(), 1);
    clock.advance(TimeDelta::seconds(1));
    assert_eq!(
        get(&app, "/directions?places=p001,p004").await.status,
        StatusCode::OK
    );
    assert_eq!(source.calls(), 2);
}
