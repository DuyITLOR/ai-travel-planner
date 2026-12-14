//! Contract tests for `POST /plans/{planId}/save` and `GET /plans/{planId}`, following
//! docs/contract/save-plan.md. The save is retired as of PA#3 (section 0): after the method and
//! token checks it always answers `410 endpoint-retired`, which the `s0_*` tests pin; saving into
//! a group is `POST /itineraries` (tests/itineraries_in_trips_contract.rs). The read (section 4.8)
//! is unchanged. Section numbers in the test names point at that file. These tests never call a
//! model.

use std::sync::{Arc, OnceLock};

use atp_api::{
    AppState,
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    config::Config,
    db::Db,
    plans::{
        model::{Item, Member, Plan, PlanStatus, Stop, Trip},
        store::{InMemoryPlanStore, PlanStore},
    },
    problem::{ProblemType, TYPE_BASE},
};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Request, StatusCode},
};
use chrono::{TimeZone, Utc};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const SECRET: &str = "contract-test-secret-not-a-real-one";

// ---------- fixture ----------

const CREATOR: Uuid = Uuid::from_u128(0xc0);
const MEMBER: Uuid = Uuid::from_u128(0x4e); // in the trips, cap 400 000
const STRANGER: Uuid = Uuid::from_u128(0x57);

const TRIP_A: Uuid = Uuid::from_u128(0xa); // budget 4 000 000
const TRIP_S: Uuid = Uuid::from_u128(0x5); // the stranger's own trip

const OK_PLAN: Uuid = Uuid::from_u128(0x100); // TRIP_A, draft v3, 300 000 per person
const SAVED_PLAN: Uuid = Uuid::from_u128(0x110); // TRIP_A, saved v2, 300 000 per person
const OTHERS_PLAN: Uuid = Uuid::from_u128(0x400); // TRIP_S, the stranger's
const HUGE_PLAN: Uuid = Uuid::from_u128(0x800); // TRIP_A, a cost past 2^53 - 1

fn members() -> Vec<Member> {
    vec![
        Member {
            user_id: CREATOR,
            cap_vnd: None,
        },
        Member {
            user_id: Uuid::from_u128(0x3),
            cap_vnd: Some(900_000),
        },
        Member {
            user_id: MEMBER,
            cap_vnd: Some(400_000),
        },
        Member {
            user_id: Uuid::from_u128(0x4),
            cap_vnd: None,
        },
    ]
}

fn item(id: &str, price: i64, qty: i64) -> Item {
    Item {
        item_id: id.into(),
        name: id.into(),
        unit_price_vnd: price,
        quantity: qty,
    }
}

fn plan(id: Uuid, trip: Uuid, by: Uuid, version: i64, items: Vec<Item>) -> Plan {
    Plan {
        id,
        trip_id: trip,
        status: PlanStatus::Draft,
        version,
        created_by: by,
        saved_at: None,
        saved_by: None,
        stops: vec![Stop {
            place_id: "hcm-ben-thanh-market".into(),
            day: "2026-12-06".into(),
            start: "09:00".into(),
            end: "10:30".into(),
            items,
        }],
    }
}

/// A plan saved under PA#2, before the save was retired: such rows are still read (4.8).
fn saved(mut p: Plan) -> Plan {
    p.status = PlanStatus::Saved;
    p.saved_at = Utc.timestamp_millis_opt(1_796_436_900_123).single();
    p.saved_by = Some(p.created_by);
    p
}

fn ok_items() -> Vec<Item> {
    // 60 000 + 2 × 120 000 = 300 000 per person
    vec![item("banh-xeo", 60_000, 1), item("ticket", 120_000, 2)]
}

fn store() -> Arc<InMemoryPlanStore> {
    let s = InMemoryPlanStore::default();
    s.insert_trip(Trip {
        id: TRIP_A,
        budget_vnd: 4_000_000,
        members: members(),
    });
    s.insert_trip(Trip {
        id: TRIP_S,
        budget_vnd: 1_000_000,
        members: vec![Member {
            user_id: STRANGER,
            cap_vnd: None,
        }],
    });
    s.insert_plan(plan(OK_PLAN, TRIP_A, CREATOR, 3, ok_items()));
    s.insert_plan(saved(plan(SAVED_PLAN, TRIP_A, CREATOR, 2, ok_items())));
    s.insert_plan(plan(OTHERS_PLAN, TRIP_S, STRANGER, 1, ok_items()));
    s.insert_plan(plan(
        HUGE_PLAN,
        TRIP_A,
        CREATOR,
        1,
        vec![item("bad-price", i64::MAX / 2, 3)],
    ));
    Arc::new(s)
}

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

fn app_with(plans: Arc<dyn PlanStore>) -> Router {
    let state = AppState::new(Db::disabled())
        .with_plans(plans)
        .with_auth(JwtVerifier::new(Some(SECRET)));
    build_app(&config(), state)
}

fn token_with(user: Uuid, secret: &str, exp_offset: i64, aud: &str) -> String {
    let exp = chrono::Utc::now().timestamp() + exp_offset;
    let claims = json!({ "sub": user, "aud": aud, "exp": exp, "role": "authenticated" });
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()).unwrap(),
    )
    .unwrap()
}

fn token(user: Uuid) -> String {
    token_with(user, SECRET, 3600, AUDIENCE)
}

// ---------- request helper ----------

/// A `POST /plans/{planId}/save` as a PA#2 client sent it.
struct Req {
    plan: String,
    auth: Option<String>,
    key: Option<String>,
    content_type: Option<&'static str>,
    body: String,
}

impl Req {
    /// What was a valid save from CREATOR for OK_PLAN at version 3.
    fn new(plan: Uuid) -> Self {
        Self {
            plan: plan.to_string(),
            auth: Some(token(CREATOR)),
            key: Some(Uuid::new_v4().to_string()),
            content_type: Some("application/json"),
            body: r#"{"expectedVersion":3}"#.into(),
        }
    }
    fn by(mut self, user: Uuid) -> Self {
        self.auth = Some(token(user));
        self
    }
    fn key(mut self, k: &str) -> Self {
        self.key = Some(k.into());
        self
    }
    fn body(mut self, b: &str) -> Self {
        self.body = b.into();
        self
    }
}

struct Res {
    status: StatusCode,
    headers: HeaderMap,
    json: Value,
}

async fn send(app: &Router, r: Req) -> Res {
    let mut b = Request::post(format!("/plans/{}/save", r.plan));
    if let Some(a) = r.auth {
        b = b.header("authorization", format!("Bearer {a}"));
    }
    if let Some(k) = r.key {
        b = b.header("idempotency-key", k);
    }
    if let Some(ct) = r.content_type {
        b = b.header("content-type", ct);
    }
    send_raw(app, b.body(Body::from(r.body)).unwrap()).await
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

async fn get(app: &Router, plan: &str, user: Option<Uuid>) -> Res {
    let mut b = Request::get(format!("/plans/{plan}"));
    if let Some(u) = user {
        b = b.header("authorization", format!("Bearer {}", token(u)));
    }
    send_raw(app, b.body(Body::empty()).unwrap()).await
}

/// One row of the problem table in section 2 of the contract.
#[derive(Debug, Clone)]
struct Row {
    slug: String,
    status: u16,
    title: String,
    /// The extra member this type carries (`errors`, `currentVersion`, `violations`), if any.
    extra: Option<String>,
}

/// The problem table of section 2, read from the contract file itself.
fn contract_table() -> &'static Vec<Row> {
    static TABLE: OnceLock<Vec<Row>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/contract/save-plan.md"
        );
        let doc = std::fs::read_to_string(path).expect("docs/contract/save-plan.md exists");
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

/// Section 2: every problem has the same shape, and `status`/`title` are the ones the
/// **contract** names for that slug (not whatever the code says).
fn assert_problem_slug(res: &Res, slug: &str) {
    let row = contract_table()
        .iter()
        .find(|r| r.slug == slug)
        .unwrap_or_else(|| panic!("`{slug}` is not in the contract's problem table"));
    let (status, title) = (&row.status, &row.title);
    assert_eq!(
        res.status.as_u16(),
        *status,
        "status for {slug}: {}",
        res.json
    );
    assert_eq!(
        res.headers["content-type"], "application/problem+json",
        "content-type for {slug}"
    );
    assert_eq!(res.json["type"], format!("{TYPE_BASE}{slug}"));
    assert_eq!(res.json["title"], title.as_str());
    assert_eq!(res.json["status"], *status);
    let detail = res.json["detail"].as_str().expect("detail is a string");
    assert!(!detail.is_empty());
    // Only the extra member the table names for this type, and that one always.
    let mut allowed = vec!["type", "title", "status", "detail"];
    if let Some(extra) = &row.extra {
        allowed.push(extra.as_str());
        assert!(
            res.json.get(extra).is_some(),
            "{slug} must carry `{extra}`: {}",
            res.json
        );
    }
    for k in res.json.as_object().unwrap().keys() {
        assert!(allowed.contains(&k.as_str()), "{slug} must not carry `{k}`");
    }
}

fn assert_problem(res: &Res, kind: ProblemType) {
    assert_problem_slug(res, kind.slug());
}

/// Section 0: the save is retired. Named by its slug, read from the contract's table.
fn assert_retired(res: &Res) {
    assert_problem_slug(res, "endpoint-retired");
    let detail = res.json["detail"].as_str().unwrap_or_default();
    assert!(
        detail.contains("POST /itineraries"),
        "the detail points to the save that replaced it: {detail}"
    );
    assert!(
        res.headers.get("idempotent-replayed").is_none(),
        "nothing is replayed"
    );
}

// ---------- section 2: the problem table is the code ----------

#[test]
fn s2_problem_table_matches_the_code() {
    let mut in_doc: Vec<(String, u16, String)> = contract_table()
        .iter()
        .map(|r| (r.slug.clone(), r.status, r.title.clone()))
        .collect();
    let mut in_code: Vec<(String, u16, String)> = ProblemType::ALL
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

#[test]
fn s0_the_contract_names_410_endpoint_retired() {
    let row = contract_table()
        .iter()
        .find(|r| r.slug == "endpoint-retired")
        .expect("section 2 has endpoint-retired");
    assert_eq!(row.status, 410);
    assert_eq!(row.extra, None);
}

// ---------- section 0: the save is retired ----------

#[tokio::test]
async fn s0_410_for_what_was_a_valid_save() {
    let res = send(&app_with(store()), Req::new(OK_PLAN)).await;
    assert_retired(&res);
}

#[tokio::test]
async fn s0_410_whatever_the_headers_body_or_plan_id() {
    let app = app_with(store());
    let mut cases: Vec<(&str, Req)> = Vec::new();
    let mut r = Req::new(OK_PLAN);
    r.key = None;
    cases.push(("no Idempotency-Key", r));
    let mut r = Req::new(OK_PLAN);
    r.content_type = Some("text/plain");
    cases.push(("text/plain", r));
    let mut r = Req::new(OK_PLAN);
    r.content_type = None;
    cases.push(("no Content-Type", r));
    cases.push(("not JSON", Req::new(OK_PLAN).body("{")));
    cases.push(("empty body", Req::new(OK_PLAN).body("")));
    cases.push(("over 16 KiB", Req::new(OK_PLAN).body(&"x".repeat(16_385))));
    cases.push((
        "a broken expectedVersion",
        Req::new(OK_PLAN).body(r#"{"expectedVersion":"3"}"#),
    ));
    cases.push((
        "a stale version",
        Req::new(OK_PLAN).body(r#"{"expectedVersion":1}"#),
    ));
    cases.push((
        "a member who did not create it",
        Req::new(OK_PLAN).by(MEMBER),
    ));
    cases.push(("a stranger", Req::new(OK_PLAN).by(STRANGER)));
    cases.push((
        "the stranger's own plan",
        Req::new(OTHERS_PLAN).by(STRANGER),
    ));
    cases.push(("a plan already saved", Req::new(SAVED_PLAN)));
    cases.push(("a plan over every budget", Req::new(HUGE_PLAN)));
    let mut r = Req::new(OK_PLAN);
    r.plan = Uuid::from_u128(0xdead).to_string();
    cases.push(("an unknown plan", r));
    let mut r = Req::new(OK_PLAN);
    r.plan = "not-a-uuid".into();
    cases.push(("a malformed plan id", r));
    let mut r = Req::new(OK_PLAN);
    r.plan = "%FF".into();
    cases.push(("a segment that is not UTF-8", r));
    for (what, r) in cases {
        let res = send(&app, r).await;
        assert_eq!(res.status, StatusCode::GONE, "{what}: {}", res.json);
        assert_retired(&res);
    }
}

#[tokio::test]
async fn s0_410_saves_nothing_and_stores_no_key() {
    let store = store();
    let app = app_with(store.clone());
    for _ in 0..2 {
        assert_retired(&send(&app, Req::new(OK_PLAN).key("same-key")).await);
    }
    let stored = store.plan(OK_PLAN).unwrap();
    assert_eq!(stored.status, PlanStatus::Draft);
    assert_eq!(stored.version, 3);
    assert!(stored.saved_at.is_none() && stored.saved_by.is_none());
    // Nothing reached the group: a member still cannot read the draft.
    assert_problem(
        &get(&app, &OK_PLAN.to_string(), Some(MEMBER)).await,
        ProblemType::NotPlanOwner,
    );
}

#[tokio::test]
async fn s0_the_bearer_scheme_is_case_insensitive_and_still_410() {
    let app = app_with(store());
    let req = Request::post(format!("/plans/{OK_PLAN}/save"))
        .header("authorization", format!("bearer {}", token(CREATOR)))
        .header("content-type", "application/json")
        .header("idempotency-key", "lower-case-scheme")
        .body(Body::from(r#"{"expectedVersion":3}"#))
        .unwrap();
    assert_retired(&send_raw(&app, req).await);
}

// ---------- section 0 step 1: the token is still checked first ----------

#[tokio::test]
async fn s0_401_without_a_token() {
    let app = app_with(store());
    let mut r = Req::new(OK_PLAN);
    r.auth = None;
    let res = send(&app, r).await;
    assert_problem(&res, ProblemType::Unauthenticated);
    assert_eq!(res.headers["www-authenticate"], "Bearer");
}

#[tokio::test]
async fn s0_401_for_bad_signature_expired_or_wrong_audience() {
    let app = app_with(store());
    for bad in [
        token_with(CREATOR, "another-project-secret", 3600, AUDIENCE),
        token_with(CREATOR, SECRET, -60, AUDIENCE),
        token_with(CREATOR, SECRET, 3600, "anon"),
        "not-a-jwt".to_string(),
    ] {
        let mut r = Req::new(OK_PLAN);
        r.auth = Some(bad);
        assert_problem(&send(&app, r).await, ProblemType::Unauthenticated);
    }
}

#[tokio::test]
async fn s0_401_before_anything_else() {
    let app = app_with(store());
    let r = Req {
        plan: "not-a-uuid".into(),
        auth: None,
        key: None,
        content_type: None,
        body: "{".into(),
    };
    assert_problem(&send(&app, r).await, ProblemType::Unauthenticated);
}

#[tokio::test]
async fn s0_a_server_without_its_jwt_secret_answers_401_to_every_token() {
    let app = build_app(&config(), AppState::new(Db::disabled()).with_plans(store()));
    let res = send(&app, Req::new(OK_PLAN)).await;
    assert_problem(&res, ProblemType::Unauthenticated);
    let res = get(&app, &OK_PLAN.to_string(), Some(CREATOR)).await;
    assert_problem(&res, ProblemType::Unauthenticated);
}

// ---------- section 0 step 0: the method, before the token ----------

#[tokio::test]
async fn s0_405_for_any_other_method_without_a_token() {
    let app = app_with(store());
    for method in ["GET", "PUT", "DELETE"] {
        let req = Request::builder()
            .method(method)
            .uri(format!("/plans/{OK_PLAN}/save"))
            .body(Body::empty())
            .unwrap();
        let res = send_raw(&app, req).await;
        assert_problem(&res, ProblemType::MethodNotAllowed);
        assert_eq!(res.headers["allow"], "POST");
    }
}

#[tokio::test]
async fn s0_any_options_is_answered_by_cors_not_405() {
    let app = app_with(store());
    let req = Request::builder()
        .method("OPTIONS")
        .uri(format!("/plans/{OK_PLAN}/save"))
        .body(Body::empty())
        .unwrap();
    let res = send_raw(&app, req).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.json, Value::Null, "empty body");
}

#[tokio::test]
async fn s1_a_browser_reads_the_410_like_any_problem() {
    let app = app_with(store());
    let req = Request::post(format!("/plans/{OK_PLAN}/save"))
        .header("origin", "http://localhost:3000")
        .header("authorization", format!("Bearer {}", token(CREATOR)))
        .header("content-type", "application/json")
        .header("idempotency-key", "cors-1")
        .body(Body::from(r#"{"expectedVersion":3}"#))
        .unwrap();
    let res = send_raw(&app, req).await;
    assert_retired(&res);
    assert_eq!(
        res.headers["access-control-allow-origin"],
        "http://localhost:3000"
    );
}

// ---------- 4.8 GET /plans/{planId}, unchanged ----------

#[tokio::test]
async fn s4_8_a_saved_plan_is_read_by_every_member_as_saved() {
    let app = app_with(store());
    for user in [CREATOR, MEMBER] {
        let res = get(&app, &SAVED_PLAN.to_string(), Some(user)).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.json);
        assert_eq!(res.headers["content-type"], "application/json");
        let p = &res.json;
        assert_eq!(p["id"], SAVED_PLAN.to_string());
        assert_eq!(p["tripId"], TRIP_A.to_string());
        assert_eq!(p["status"], "saved");
        assert_eq!(p["version"], 2);
        assert_eq!(p["createdBy"], CREATOR.to_string());
        assert_eq!(p["savedBy"], CREATOR.to_string());
        // milliseconds and Z: 2026-12-05T02:15:00.123Z
        assert_eq!(p["savedAt"], "2026-12-05T02:15:00.123Z");
        let stop = &p["stops"][0];
        assert_eq!(stop["placeId"], "hcm-ben-thanh-market");
        assert_eq!(stop["day"], "2026-12-06");
        assert_eq!(stop["items"][1]["unitPriceVnd"], 120_000);
        assert_eq!(stop["costPerPersonVnd"], 300_000);
        assert_eq!(
            p["cost"],
            json!({ "perPersonVnd": 300_000, "memberCount": 4, "totalVnd": 1_200_000, "budgetVnd": 4_000_000 })
        );
        assert!(p["cost"]["totalVnd"].is_i64());
    }
}

#[tokio::test]
async fn s4_8_a_draft_is_seen_only_by_its_creator() {
    let app = app_with(store());
    let res = get(&app, &OK_PLAN.to_string(), Some(CREATOR)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["status"], "draft");
    assert_eq!(res.json["version"], 3);
    assert!(res.json["savedAt"].is_null() && res.json["savedBy"].is_null());
    let obj = res.json.as_object().unwrap();
    for k in [
        "id",
        "tripId",
        "status",
        "version",
        "createdBy",
        "savedAt",
        "savedBy",
        "stops",
        "cost",
    ] {
        assert!(obj.contains_key(k), "missing {k}");
    }
    let res = get(&app, &OK_PLAN.to_string(), Some(MEMBER)).await;
    assert_problem(&res, ProblemType::NotPlanOwner);
}

#[tokio::test]
async fn s4_8_404_for_a_stranger_an_unknown_or_a_malformed_id() {
    let app = app_with(store());
    for (plan, user) in [
        (OK_PLAN.to_string(), STRANGER),
        (Uuid::from_u128(0xdead).to_string(), CREATOR),
        ("not-a-uuid".to_string(), CREATOR),
        (OK_PLAN.simple().to_string(), CREATOR),
        (format!("{{{OK_PLAN}}}"), CREATOR),
        (format!("urn:uuid:{OK_PLAN}"), CREATOR),
        ("%FF".to_string(), CREATOR),
    ] {
        assert_problem(
            &get(&app, &plan, Some(user)).await,
            ProblemType::PlanNotFound,
        );
    }
    // Upper case is the same id.
    let upper = OK_PLAN.to_string().to_uppercase();
    assert_eq!(
        get(&app, &upper, Some(CREATOR)).await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn s4_8_401_before_the_id_is_looked_at() {
    let app = app_with(store());
    for plan in [OK_PLAN.to_string(), "not-a-uuid".to_string()] {
        let res = get(&app, &plan, None).await;
        assert_problem(&res, ProblemType::Unauthenticated);
        assert_eq!(res.headers["www-authenticate"], "Bearer");
    }
}

#[tokio::test]
async fn s4_8_405_for_any_other_method_without_a_token() {
    let app = app_with(store());
    for method in ["POST", "PUT", "PATCH", "DELETE"] {
        let req = Request::builder()
            .method(method)
            .uri(format!("/plans/{OK_PLAN}"))
            .body(Body::empty())
            .unwrap();
        let res = send_raw(&app, req).await;
        assert_problem(&res, ProblemType::MethodNotAllowed);
        assert_eq!(res.headers["allow"], "GET, HEAD");
    }
}

#[tokio::test]
async fn s4_8_head_is_answered_like_get_without_a_body() {
    let app = app_with(store());
    let req = Request::head(format!("/plans/{OK_PLAN}"))
        .header("authorization", format!("Bearer {}", token(CREATOR)))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["content-type"], "application/json");
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    assert!(bytes.is_empty());
}

#[tokio::test]
async fn s3_a_stored_plan_that_breaks_section_3_is_never_shown() {
    type Break = fn(&mut Plan);
    fn second_stop(p: &mut Plan, day: &str, start: &str, end: &str) {
        let mut stop = p.stops[0].clone();
        stop.day = day.into();
        stop.start = start.into();
        stop.end = end.into();
        p.stops.push(stop);
    }
    let broken: [(&str, Break); 13] = [
        ("quantity 0", |p| p.stops[0].items[0].quantity = 0),
        ("start 25:00", |p| p.stops[0].start = "25:00".into()),
        ("end 9:00", |p| p.stops[0].end = "9:00".into()),
        ("day 2026-13-01", |p| p.stops[0].day = "2026-13-01".into()),
        ("version 0", |p| p.version = 0),
        ("end before start", |p| p.stops[0].end = "08:00".into()),
        ("overlap", |p| {
            second_stop(p, "2026-12-06", "10:00", "11:00")
        }),
        ("out of order", |p| {
            second_stop(p, "2026-12-05", "09:00", "10:00")
        }),
        ("start ' 9:00'", |p| p.stops[0].start = " 9:00".into()),
        ("end '10: 5'", |p| p.stops[0].end = "10: 5".into()),
        ("day '2026-12- 6'", |p| p.stops[0].day = "2026-12- 6".into()),
        ("day '+999-12-06'", |p| p.stops[0].day = "+999-12-06".into()),
        ("quantity 2^53", |p| {
            p.stops[0].items[0].quantity = 9_007_199_254_740_992
        }),
    ];
    for (what, breaks) in broken {
        let store = store();
        let mut p = plan(OK_PLAN, TRIP_A, CREATOR, 3, vec![item("t", 1_000, 1)]);
        breaks(&mut p);
        store.insert_plan(p);
        let app = app_with(store);
        let res = get(&app, &OK_PLAN.to_string(), Some(CREATOR)).await;
        assert_problem(&res, ProblemType::Internal);
        // A 500 never says why (section 2).
        let text = res.json.to_string();
        assert!(
            !text.contains("malformed") && !text.contains("stored"),
            "{what}: {text}"
        );
    }
}

#[tokio::test]
async fn s3_stops_may_touch_and_span_days() {
    let store = store();
    let mut p = plan(OK_PLAN, TRIP_A, CREATOR, 3, vec![item("t", 1_000, 1)]);
    let mut next = p.stops[0].clone();
    next.start = "10:30".into(); // the first one ends at 10:30
    next.end = "11:00".into();
    let mut tomorrow = p.stops[0].clone();
    tomorrow.day = "2026-12-07".into();
    tomorrow.start = "08:00".into();
    tomorrow.end = "08:30".into();
    p.stops.extend([next, tomorrow]);
    store.insert_plan(p);
    let app = app_with(store);
    let res = get(&app, &OK_PLAN.to_string(), Some(CREATOR)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
}

#[tokio::test]
async fn s3_stored_amounts_are_reported_within_0_and_2_pow_53_minus_1() {
    let app = app_with(store());
    let res = get(&app, &HUGE_PLAN.to_string(), Some(CREATOR)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    let stop = &res.json["stops"][0];
    assert_eq!(stop["items"][0]["unitPriceVnd"], 9_007_199_254_740_991_i64);
    assert_eq!(stop["costPerPersonVnd"], 9_007_199_254_740_991_i64);
    assert_eq!(res.json["cost"]["totalVnd"], 9_007_199_254_740_991_i64);
}

#[tokio::test]
async fn s3_a_budget_past_2_pow_53_minus_1_is_reported_as_2_pow_53_minus_1() {
    let s = InMemoryPlanStore::default();
    s.insert_trip(Trip {
        id: TRIP_A,
        budget_vnd: i64::MAX,
        members: vec![Member {
            user_id: CREATOR,
            cap_vnd: Some(-5),
        }],
    });
    s.insert_plan(plan(OK_PLAN, TRIP_A, CREATOR, 1, vec![item("t", 1, 1)]));
    let app = app_with(Arc::new(s));
    let res = get(&app, &OK_PLAN.to_string(), Some(CREATOR)).await;
    assert_eq!(res.json["cost"]["budgetVnd"], 9_007_199_254_740_991_i64);
}

#[tokio::test]
async fn s3_a_member_leaving_sends_a_saved_plan_back_to_draft() {
    let store = store();
    let app = app_with(store.clone());
    store.remove_member(TRIP_A, MEMBER);
    let now = get(&app, &SAVED_PLAN.to_string(), Some(CREATOR)).await;
    assert_eq!(now.json["status"], "draft");
    assert_eq!(now.json["version"], 3);
    assert_eq!(now.json["cost"]["memberCount"], 3);
    assert!(now.json["savedAt"].is_null() && now.json["savedBy"].is_null());
}

#[tokio::test]
async fn s3_a_changed_trip_sends_a_saved_plan_back_to_draft() {
    let store = store();
    let app = app_with(store.clone());
    store.insert_trip(Trip {
        id: TRIP_A,
        budget_vnd: 100_000,
        members: members(),
    });
    let now = get(&app, &SAVED_PLAN.to_string(), Some(CREATOR)).await;
    assert_eq!(now.json["status"], "draft");
    assert_eq!(now.json["version"], 3);
    assert_eq!(now.json["cost"]["budgetVnd"], 100_000);
    // A member other than the creator no longer sees it: it is a draft again.
    assert_problem(
        &get(&app, &SAVED_PLAN.to_string(), Some(MEMBER)).await,
        ProblemType::NotPlanOwner,
    );
}
