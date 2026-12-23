//! Contract tests for admin review and business applications, following docs/contract/admin.md.
//! Section numbers in the test names point at that file. Profiles and posts live in
//! `InMemoryPostStore`, reports and travel profiles in `InMemoryCompanionStore`, and
//! `InMemoryAdminStore` works on both; tokens are checked against a fixed secret. These tests
//! reach no network and call no LLM.

use std::sync::{Arc, OnceLock};

use atp_api::{
    AppState,
    admin::{
        model::{
            AdminApplication, AdminPlaceReport, AdminPost, AdminReport, Application, Business,
            BusinessFlag, CompanionVisibility, NewApplication, NewPlaceReport, Overview,
            PlaceReport, PlaceReportReview, ReportReview, Review,
        },
        store::{AdminStore, InMemoryAdminStore, PostQuery, StoreError, StoreFuture},
    },
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    companions::{model::ReportStatus, store::InMemoryCompanionStore},
    config::Config,
    db::Db,
    posts::{memory::InMemoryPostStore, model::ReviewStatus},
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

const SECRET: &str = "admin-contract-test-secret-not-a-real-one";

const ADMIN: Uuid = Uuid::from_u128(0xad00_0000_0000_4000_8000_0000_0000_0001);
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
/// A verified business.
const SHOP: Uuid = Uuid::from_u128(0x0b7e_1d2c_1111_4222_8333_9444_5555_6666);
/// Files a business application.
const KHOA: Uuid = Uuid::from_u128(0x2222_3333_4444_4555_8666_7777_8888_9999);
const TUAN: Uuid = Uuid::from_u128(0x1a2b_3c4d_5e6f_4a1b_8c2d_3e4f_5a6b_7c8d);
const AN: Uuid = Uuid::from_u128(0x3c4d_5e6f_7a8b_4c9d_8e0f_1a2b_3c4d_5e6f);
/// A valid token whose account has no `profiles` row.
const NOBODY: Uuid = Uuid::from_u128(0x99);

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

struct Fixture {
    app: Router,
    posts: Arc<InMemoryPostStore>,
    companions: Arc<InMemoryCompanionStore>,
}

fn fixture() -> Fixture {
    let posts = InMemoryPostStore::default();
    posts.insert_profile(ADMIN, "Quản trị", false);
    posts.set_admin(ADMIN, true);
    posts.insert_profile(LINH, "Linh", false);
    posts.insert_profile(SHOP, "Phở Hoà", true);
    posts.insert_profile(KHOA, "Khoa", false);
    posts.insert_profile(TUAN, "Tuấn", false);
    posts.insert_profile(AN, "An", false);
    posts.insert_place("p001", "Chợ Bến Thành", "market", "Quận 1");
    let posts = Arc::new(posts);

    let companions = InMemoryCompanionStore::default();
    for (user, name) in [(LINH, "Linh"), (TUAN, "Tuấn"), (AN, "An")] {
        companions.insert_account(user, name, None);
        companions.insert_travel_profile(user, &["culture"], Some("moderate"), None, &[]);
    }
    let companions = Arc::new(companions);

    let admin = Arc::new(InMemoryAdminStore::new(posts.clone(), companions.clone()));
    let state = AppState::new(Db::disabled())
        .with_posts(posts.clone())
        .with_companions(companions.clone())
        .with_admin(admin)
        .with_auth(JwtVerifier::new(Some(SECRET)));
    Fixture {
        app: build_app(&config(), state),
        posts,
        companions,
    }
}

fn app() -> Router {
    fixture().app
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

/// A store whose caller is an admin and whose every other call fails the way an unforeseen
/// database error does.
struct Broken;

fn boom<'a, T: Send + 'a>() -> StoreFuture<'a, T> {
    Box::pin(async { Err(StoreError::Internal("boom: select * from secret".into())) })
}

impl AdminStore for Broken {
    fn is_admin(&self, _: Uuid) -> StoreFuture<'_, bool> {
        Box::pin(async { Ok(true) })
    }
    fn my_application(&self, _: Uuid) -> StoreFuture<'_, Option<Application>> {
        boom()
    }
    fn apply(&self, _: Uuid, _: NewApplication) -> StoreFuture<'_, Application> {
        boom()
    }
    fn overview(&self) -> StoreFuture<'_, Overview> {
        boom()
    }
    fn posts(&self, _: Uuid, _: PostQuery) -> StoreFuture<'_, Vec<AdminPost>> {
        boom()
    }
    fn review_post(&self, _: Uuid, _: Uuid, _: Review) -> StoreFuture<'_, AdminPost> {
        boom()
    }
    fn applications(&self, _: ReviewStatus) -> StoreFuture<'_, Vec<AdminApplication>> {
        boom()
    }
    fn review_application(&self, _: Uuid, _: Uuid, _: Review) -> StoreFuture<'_, AdminApplication> {
        boom()
    }
    fn businesses(&self) -> StoreFuture<'_, Vec<Business>> {
        boom()
    }
    fn set_business(&self, _: Uuid, _: bool) -> StoreFuture<'_, BusinessFlag> {
        boom()
    }
    fn set_companion_visibility(&self, _: Uuid, _: bool) -> StoreFuture<'_, CompanionVisibility> {
        boom()
    }
    fn reports(&self, _: ReportStatus) -> StoreFuture<'_, Vec<AdminReport>> {
        boom()
    }
    fn review_report(&self, _: Uuid, _: Uuid, _: ReportReview) -> StoreFuture<'_, AdminReport> {
        boom()
    }
    fn report_place(&self, _: Uuid, _: String, _: NewPlaceReport) -> StoreFuture<'_, PlaceReport> {
        boom()
    }
    fn place_reports(&self, _: ReportStatus) -> StoreFuture<'_, Vec<AdminPlaceReport>> {
        boom()
    }
    fn review_place_report(
        &self,
        _: Uuid,
        _: Uuid,
        _: PlaceReportReview,
    ) -> StoreFuture<'_, AdminPlaceReport> {
        boom()
    }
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

async fn get(app: &Router, path: &str, user: Uuid) -> Res {
    send(app, Method::GET, path, user, None).await
}

async fn ok(app: &Router, method: Method, path: &str, user: Uuid, body: Option<Value>) -> Value {
    let res = send(app, method, path, user, body).await;
    assert!(
        res.status.is_success(),
        "{path}: {} {}",
        res.status,
        res.json
    );
    res.json
}

async fn promo(app: &Router, user: Uuid, body: &str) -> String {
    let res = send(
        app,
        Method::POST,
        "/posts",
        user,
        Some(json!({ "body": body, "kind": "promo" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    assert_eq!(res.json["status"], "pending");
    res.json["id"].as_str().unwrap().to_string()
}

fn bodies(v: &Value) -> Vec<String> {
    v["posts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["body"].as_str().unwrap().to_string())
        .collect()
}

/// A body-less request to every endpoint of section 3, with a body where it takes one.
fn every_endpoint() -> Vec<(Method, String, Option<Value>)> {
    let id = Uuid::new_v4();
    vec![
        (Method::GET, "/me/business-application".into(), None),
        (
            Method::POST,
            "/me/business-application".into(),
            Some(json!({ "businessName": "Quán", "contact": "0901" })),
        ),
        (Method::GET, "/admin/overview".into(), None),
        (Method::GET, "/admin/posts".into(), None),
        (
            Method::POST,
            format!("/admin/posts/{id}/review"),
            Some(json!({ "decision": "approve" })),
        ),
        (Method::GET, "/admin/business-applications".into(), None),
        (
            Method::POST,
            format!("/admin/business-applications/{id}/review"),
            Some(json!({ "decision": "approve" })),
        ),
        (Method::GET, "/admin/businesses".into(), None),
        (
            Method::PUT,
            format!("/admin/users/{id}/business"),
            Some(json!({ "isVerifiedBusiness": true })),
        ),
        (
            Method::PUT,
            format!("/admin/users/{id}/companion-visibility"),
            Some(json!({ "hidden": false })),
        ),
        (Method::GET, "/admin/reports".into(), None),
        (
            Method::POST,
            format!("/admin/reports/{id}/review"),
            Some(json!({ "decision": "resolve" })),
        ),
        (
            Method::POST,
            "/places/p001/reports".into(),
            Some(json!({ "reason": "closed" })),
        ),
        (Method::GET, "/admin/place-reports".into(), None),
        (
            Method::POST,
            format!("/admin/place-reports/{id}/review"),
            Some(json!({ "decision": "resolve" })),
        ),
    ]
}

fn admin_endpoints() -> Vec<(Method, String, Option<Value>)> {
    every_endpoint()
        .into_iter()
        .filter(|(_, path, _)| path.starts_with("/admin/"))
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
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/contract/admin.md");
        let doc = std::fs::read_to_string(path).expect("docs/contract/admin.md exists");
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
    let mut in_code: Vec<(String, u16, String)> = ProblemType::ADMIN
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
    let app = app();
    let tokens = [
        None,
        Some(token_expiring(ADMIN, -10)),
        Some("not-a-jwt".to_string()),
    ];
    for (method, path, body) in every_endpoint() {
        for token in &tokens {
            let mut b = Request::builder()
                .method(&method)
                .uri(&path)
                .header("content-type", "application/json");
            if let Some(t) = token {
                b = b.header("authorization", format!("Bearer {t}"));
            }
            let body = body.as_ref().map_or(String::new(), Value::to_string);
            let res = send_raw(&app, b.body(Body::from(body)).unwrap()).await;
            assert_problem(&res, ProblemType::Unauthenticated);
            assert_eq!(res.headers["www-authenticate"], "Bearer");
        }
    }
    // Nothing was written by the refused requests.
    let overview = ok(&app, Method::GET, "/admin/overview", ADMIN, None).await;
    assert_eq!(overview["pendingApplications"], 0);
}

#[tokio::test]
async fn s2_401_comes_before_403_and_everything_after() {
    let app = app();
    let req = Request::post("/admin/posts/not-a-uuid/review")
        .body(Body::from("not json"))
        .unwrap();
    assert_problem(&send_raw(&app, req).await, ProblemType::Unauthenticated);
}

#[tokio::test]
async fn s2_403_for_a_caller_who_is_not_an_admin() {
    let app = app();
    // A user, a verified business and an account without a profile.
    for user in [LINH, SHOP, NOBODY] {
        for (method, path, body) in admin_endpoints() {
            let res = send(&app, method, &path, user, body).await;
            assert_problem(&res, ProblemType::NotAdmin);
        }
    }
}

#[tokio::test]
async fn s2_403_comes_before_the_body_the_query_and_the_path_id() {
    let app = app();
    let token = token(LINH);
    for (method, path) in [
        (Method::POST, "/admin/posts/nope/review"),
        (Method::POST, "/admin/business-applications/nope/review"),
        (Method::PUT, "/admin/users/nope/business"),
        (Method::PUT, "/admin/users/nope/companion-visibility"),
        (Method::POST, "/admin/reports/nope/review"),
        (Method::POST, "/admin/place-reports/nope/review"),
    ] {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", format!("Bearer {token}"))
            .body(Body::from("x".repeat(20_000)))
            .unwrap();
        assert_problem(&send_raw(&app, req).await, ProblemType::NotAdmin);
    }
    for path in [
        "/admin/posts?status=nope&limit=0",
        "/admin/business-applications?status=nope",
        "/admin/reports?status=nope",
        "/admin/place-reports?status=nope",
    ] {
        assert_problem(&get(&app, path, LINH).await, ProblemType::NotAdmin);
    }
}

#[tokio::test]
async fn s2_405_names_the_allowed_methods() {
    let app = app();
    let id = Uuid::new_v4();
    for (method, path, allow) in [
        (
            Method::DELETE,
            "/me/business-application".to_string(),
            "GET, HEAD, POST",
        ),
        (Method::POST, "/admin/overview".into(), "GET, HEAD"),
        (Method::POST, "/admin/posts".into(), "GET, HEAD"),
        (Method::GET, format!("/admin/posts/{id}/review"), "POST"),
        (
            Method::POST,
            "/admin/business-applications".into(),
            "GET, HEAD",
        ),
        (
            Method::PUT,
            format!("/admin/business-applications/{id}/review"),
            "POST",
        ),
        (Method::DELETE, "/admin/businesses".into(), "GET, HEAD"),
        (Method::POST, format!("/admin/users/{id}/business"), "PUT"),
        (
            Method::GET,
            format!("/admin/users/{id}/companion-visibility"),
            "PUT",
        ),
        (Method::PUT, "/admin/reports".into(), "GET, HEAD"),
        (Method::GET, format!("/admin/reports/{id}/review"), "POST"),
        (Method::GET, "/places/p001/reports".into(), "POST"),
        (Method::PUT, "/admin/place-reports".into(), "GET, HEAD"),
        (
            Method::GET,
            format!("/admin/place-reports/{id}/review"),
            "POST",
        ),
    ] {
        let res = send(&app, method, &path, ADMIN, None).await;
        assert_problem(&res, ProblemType::MethodNotAllowed);
        assert_eq!(res.headers["allow"], allow);
    }
    for path in ["/admin/overview", "/me/business-application"] {
        let res = send(&app, Method::HEAD, path, ADMIN, None).await;
        assert_eq!(res.status, StatusCode::OK, "{path}");
    }
}

#[tokio::test]
async fn s2_a_malformed_or_unknown_id_is_the_404_of_its_resource() {
    let app = app();
    let unknown = Uuid::new_v4();
    let simple = unknown.simple().to_string();
    let braced = unknown.braced().to_string();
    let urn = unknown.urn().to_string();
    let unknown = unknown.to_string();
    for id in [
        "nope",
        simple.as_str(),
        braced.as_str(),
        urn.as_str(),
        unknown.as_str(),
    ] {
        for (method, path, body, kind) in [
            (
                Method::POST,
                format!("/admin/posts/{id}/review"),
                json!({ "decision": "approve" }),
                ProblemType::PostNotFound,
            ),
            (
                Method::POST,
                format!("/admin/business-applications/{id}/review"),
                json!({ "decision": "approve" }),
                ProblemType::ApplicationNotFound,
            ),
            (
                Method::PUT,
                format!("/admin/users/{id}/business"),
                json!({ "isVerifiedBusiness": true }),
                ProblemType::ProfileNotFound,
            ),
            (
                Method::PUT,
                format!("/admin/users/{id}/companion-visibility"),
                json!({ "hidden": true }),
                ProblemType::ProfileNotFound,
            ),
            (
                Method::POST,
                format!("/admin/reports/{id}/review"),
                json!({ "decision": "resolve" }),
                ProblemType::ReportNotFound,
            ),
            (
                Method::POST,
                format!("/admin/place-reports/{id}/review"),
                json!({ "decision": "resolve" }),
                ProblemType::ReportNotFound,
            ),
            (
                Method::POST,
                format!("/places/{id}/reports"),
                json!({ "reason": "closed" }),
                ProblemType::PlaceNotFound,
            ),
        ] {
            let res = send(&app, method, &path, ADMIN, Some(body)).await;
            assert_problem(&res, kind);
        }
    }
}

#[tokio::test]
async fn s2_body_checks_run_in_order_content_type_size_json_fields_then_id() {
    let app = app();
    let cases = [
        (Method::POST, "/me/business-application", KHOA),
        (Method::POST, "/admin/posts/nope/review", ADMIN),
        (
            Method::POST,
            "/admin/business-applications/nope/review",
            ADMIN,
        ),
        (Method::PUT, "/admin/users/nope/business", ADMIN),
        (Method::PUT, "/admin/users/nope/companion-visibility", ADMIN),
        (Method::POST, "/admin/reports/nope/review", ADMIN),
        (Method::POST, "/places/nope/reports", LINH),
        (Method::POST, "/admin/place-reports/nope/review", ADMIN),
    ];
    for (method, path, user) in cases {
        let req = |content_type: Option<&str>, body: String| {
            let mut b = Request::builder()
                .method(method.clone())
                .uri(path)
                .header("authorization", format!("Bearer {}", token(user)));
            if let Some(ct) = content_type {
                b = b.header("content-type", ct);
            }
            b.body(Body::from(body)).unwrap()
        };
        // 3. Content-Type comes before the size and the JSON.
        let res = send_raw(&app, req(None, "x".repeat(20_000))).await;
        assert_problem(&res, ProblemType::UnsupportedMediaType);
        let res = send_raw(&app, req(Some("text/plain"), "{}".into())).await;
        assert_problem(&res, ProblemType::UnsupportedMediaType);
        // 4. Size comes before the JSON.
        let res = send_raw(&app, req(Some("application/json"), "x".repeat(20_000))).await;
        assert_problem(&res, ProblemType::BodyTooLarge);
        // 5. JSON: an empty body is not JSON either; JSON that is not an object.
        let res = send_raw(&app, req(Some("application/json"), "".into())).await;
        assert_problem(&res, ProblemType::InvalidJson);
        let res = send_raw(
            &app,
            req(Some("Application/JSON; charset=utf-8"), "[]".into()),
        )
        .await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), [""]);
        // 6. Fields come before 7. the path id.
        let res = send_raw(&app, req(Some("application/json"), "{}".into())).await;
        assert_problem(&res, ProblemType::Validation);
        assert!(!pointers(&res).is_empty());
    }
}

// ---------- 5.2 / 5.3 promo posts ----------

#[tokio::test]
async fn s5_3_an_approved_promo_shows_in_everyone_s_feed() {
    let app = app();
    let id = promo(&app, SHOP, "Giảm 20% cuối tuần").await;
    assert!(bodies(&ok(&app, Method::GET, "/posts", LINH, None).await).is_empty());

    let queue = ok(&app, Method::GET, "/admin/posts", ADMIN, None).await;
    assert_eq!(bodies(&queue), ["Giảm 20% cuối tuần"]);
    assert_eq!(queue["posts"][0]["status"], "pending");
    assert_eq!(queue["posts"][0]["reviewedAt"], Value::Null);
    assert_eq!(queue["posts"][0]["reviewedBy"], Value::Null);
    assert_eq!(queue["nextBefore"], Value::Null);
    let overview = ok(&app, Method::GET, "/admin/overview", ADMIN, None).await;
    assert_eq!(overview["pendingPosts"], 1);

    let path = format!("/admin/posts/{id}/review");
    let res = send(
        &app,
        Method::POST,
        &path,
        ADMIN,
        Some(json!({ "decision": "approve" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["id"], id);
    assert_eq!(res.json["status"], "approved");
    assert_eq!(res.json["reviewedBy"], json!(ADMIN));
    assert!(res.json["reviewedAt"].as_str().unwrap().ends_with('Z'));

    let feed = ok(&app, Method::GET, "/posts", LINH, None).await;
    assert_eq!(bodies(&feed), ["Giảm 20% cuối tuần"]);
    assert_eq!(feed["posts"][0]["status"], "approved");
    let promos = ok(&app, Method::GET, "/posts?filter=promo", LINH, None).await;
    assert_eq!(bodies(&promos), ["Giảm 20% cuối tuần"]);
    let overview = ok(&app, Method::GET, "/admin/overview", ADMIN, None).await;
    assert_eq!(overview["pendingPosts"], 0);
    let approved = ok(
        &app,
        Method::GET,
        "/admin/posts?status=approved",
        ADMIN,
        None,
    )
    .await;
    assert_eq!(bodies(&approved), ["Giảm 20% cuối tuần"]);

    // 8. A decision is final.
    for decision in ["approve", "reject"] {
        let res = send(
            &app,
            Method::POST,
            &path,
            ADMIN,
            Some(json!({ "decision": decision, "note": "đổi ý" })),
        )
        .await;
        assert_problem(&res, ProblemType::AlreadyReviewed);
    }
    let feed = ok(&app, Method::GET, "/posts", LINH, None).await;
    assert_eq!(feed["posts"][0]["status"], "approved");
}

#[tokio::test]
async fn s5_3_a_rejection_needs_a_note_that_only_the_author_sees() {
    let app = app();
    let id = promo(&app, SHOP, "Mua 1 tặng 1").await;
    let path = format!("/admin/posts/{id}/review");
    for body in [
        json!({ "decision": "reject" }),
        json!({ "decision": "reject", "note": "   " }),
        json!({ "decision": "reject", "note": null }),
    ] {
        let res = send(&app, Method::POST, &path, ADMIN, Some(body)).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["/note"]);
    }
    let res = send(
        &app,
        Method::POST,
        &path,
        ADMIN,
        Some(json!({ "decision": "maybe", "note": 3 })),
    )
    .await;
    assert_eq!(pointers(&res), ["/decision", "/note"]);

    let res = send(
        &app,
        Method::POST,
        &path,
        ADMIN,
        Some(json!({ "decision": "reject", "note": "  Thiếu giá cụ thể  " })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["status"], "rejected");
    assert_eq!(res.json["reviewNote"], "Thiếu giá cụ thể");

    // The author sees the reason under `mine`; nobody else sees the post.
    let mine = ok(&app, Method::GET, "/posts?filter=mine", SHOP, None).await;
    assert_eq!(mine["posts"][0]["status"], "rejected");
    assert_eq!(mine["posts"][0]["reviewNote"], "Thiếu giá cụ thể");
    assert!(bodies(&ok(&app, Method::GET, "/posts", SHOP, None).await).is_empty());
    assert!(bodies(&ok(&app, Method::GET, "/posts", LINH, None).await).is_empty());
    let rejected = ok(
        &app,
        Method::GET,
        "/admin/posts?status=rejected",
        ADMIN,
        None,
    )
    .await;
    assert_eq!(rejected["posts"][0]["reviewNote"], "Thiếu giá cụ thể");
    assert_problem(
        &send(
            &app,
            Method::POST,
            &path,
            ADMIN,
            Some(json!({ "decision": "approve" })),
        )
        .await,
        ProblemType::AlreadyReviewed,
    );
}

#[tokio::test]
async fn s5_3_others_cannot_like_or_comment_on_a_pending_promo() {
    let app = app();
    let id = promo(&app, SHOP, "Khai trương").await;
    // docs/contract/posts.md 4.10: for anyone but the author it does not exist.
    for (method, path, body) in [
        (Method::PUT, format!("/posts/{id}/like"), None),
        (Method::DELETE, format!("/posts/{id}/like"), None),
        (
            Method::POST,
            format!("/posts/{id}/comments"),
            Some(json!({ "body": "hay" })),
        ),
        (Method::DELETE, format!("/posts/{id}"), None),
    ] {
        for user in [LINH, ADMIN] {
            let res = send(&app, method.clone(), &path, user, body.clone()).await;
            assert_eq!(res.status, StatusCode::NOT_FOUND, "{path}: {}", res.json);
            assert_eq!(res.json["type"], format!("{TYPE_BASE}post-not-found"));
        }
    }
    ok(
        &app,
        Method::POST,
        &format!("/admin/posts/{id}/review"),
        ADMIN,
        Some(json!({ "decision": "approve" })),
    )
    .await;
    let res = send(&app, Method::PUT, &format!("/posts/{id}/like"), LINH, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn s5_3_a_moment_is_not_a_promo_post() {
    let app = app();
    let res = send(
        &app,
        Method::POST,
        "/posts",
        LINH,
        Some(json!({ "body": "Cà phê sáng" })),
    )
    .await;
    let id = res.json["id"].as_str().unwrap().to_string();
    let res = send(
        &app,
        Method::POST,
        &format!("/admin/posts/{id}/review"),
        ADMIN,
        Some(json!({ "decision": "approve" })),
    )
    .await;
    assert_problem(&res, ProblemType::PostNotFound);
    let queue = ok(
        &app,
        Method::GET,
        "/admin/posts?status=approved",
        ADMIN,
        None,
    )
    .await;
    assert!(bodies(&queue).is_empty());
}

#[tokio::test]
async fn s5_2_query_rules_and_pages() {
    let app = app();
    let res = get(&app, "/admin/posts?status=hot&before=2026&limit=0", ADMIN).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["?status", "?before", "?limit"]);
    let res = get(&app, "/admin/posts?limit=51", ADMIN).await;
    assert_eq!(pointers(&res), ["?limit"]);

    for n in 1..=3 {
        promo(&app, SHOP, &format!("promo {n}")).await;
    }
    let first = ok(&app, Method::GET, "/admin/posts?limit=2", ADMIN, None).await;
    assert_eq!(bodies(&first), ["promo 3", "promo 2"]);
    let before = first["nextBefore"].as_str().unwrap().to_string();
    let last = ok(
        &app,
        Method::GET,
        &format!("/admin/posts?limit=2&before={before}"),
        ADMIN,
        None,
    )
    .await;
    assert_eq!(bodies(&last), ["promo 1"]);
    assert_eq!(last["nextBefore"], Value::Null);
}

// ---------- 4 / 5.4–5.7 business applications ----------

#[tokio::test]
async fn s4_s5_5_an_approved_application_makes_a_business() {
    let app = app();
    let mine = ok(&app, Method::GET, "/me/business-application", KHOA, None).await;
    assert_eq!(mine, json!({ "application": null }));

    let res = send(
        &app,
        Method::POST,
        "/me/business-application",
        KHOA,
        Some(json!({
            "businessName": "  Cà phê Phố Cũ ", "contact": " 0901 234 567 ",
            "detail": "Quán ở quận 1", "placeId": "p001", "status": "approved"
        })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    let filed = res.json.clone();
    assert_eq!(filed["status"], "pending");
    assert_eq!(filed["businessName"], "Cà phê Phố Cũ");
    assert_eq!(filed["contact"], "0901 234 567");
    assert_eq!(filed["placeId"], "p001");
    assert_eq!(filed["reviewNote"], Value::Null);
    assert_eq!(filed["reviewedAt"], Value::Null);
    let id = filed["id"].as_str().unwrap().to_string();

    // 4.2: one pending application at a time.
    let again = send(
        &app,
        Method::POST,
        "/me/business-application",
        KHOA,
        Some(json!({ "businessName": "Khác", "contact": "x" })),
    )
    .await;
    assert_problem(&again, ProblemType::ApplicationPending);
    let mine = ok(&app, Method::GET, "/me/business-application", KHOA, None).await;
    assert_eq!(mine["application"], filed);

    let list = ok(
        &app,
        Method::GET,
        "/admin/business-applications",
        ADMIN,
        None,
    )
    .await;
    assert_eq!(list["applications"].as_array().unwrap().len(), 1);
    assert_eq!(list["applications"][0]["id"], id);
    assert_eq!(
        list["applications"][0]["applicant"],
        json!({ "id": KHOA, "displayName": "Khoa", "avatarPath": null, "isVerifiedBusiness": false })
    );
    let overview = ok(&app, Method::GET, "/admin/overview", ADMIN, None).await;
    assert_eq!(overview["pendingApplications"], 1);

    let path = format!("/admin/business-applications/{id}/review");
    let res = send(
        &app,
        Method::POST,
        &path,
        ADMIN,
        Some(json!({ "decision": "approve" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["status"], "approved");
    assert_eq!(res.json["applicant"]["isVerifiedBusiness"], true);
    assert!(res.json["reviewedAt"].as_str().is_some());

    let me = ok(&app, Method::GET, "/me", KHOA, None).await;
    assert_eq!(me["isVerifiedBusiness"], true);
    assert_eq!(me["isAdmin"], false);
    promo(&app, KHOA, "Khai trương giảm 10%").await;

    assert_problem(
        &send(
            &app,
            Method::POST,
            &path,
            ADMIN,
            Some(json!({ "decision": "reject", "note": "nhầm" })),
        )
        .await,
        ProblemType::AlreadyReviewed,
    );
    let res = send(
        &app,
        Method::POST,
        "/me/business-application",
        KHOA,
        Some(json!({ "businessName": "Quán", "contact": "x" })),
    )
    .await;
    assert_problem(&res, ProblemType::AlreadyVerifiedBusiness);

    let approved = ok(
        &app,
        Method::GET,
        "/admin/business-applications?status=approved",
        ADMIN,
        None,
    )
    .await;
    assert_eq!(approved["applications"][0]["id"], id);
    let businesses = ok(&app, Method::GET, "/admin/businesses", ADMIN, None).await;
    let list = businesses["businesses"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["id"], json!(KHOA));
    assert_eq!(list[0]["approvedAt"], res_time(&approved));
    // Phở Hoà was made a business by SQL.
    assert_eq!(
        list[1],
        json!({ "id": SHOP, "displayName": "Phở Hoà", "avatarPath": null, "approvedAt": null })
    );
}

fn res_time(list: &Value) -> Value {
    list["applications"][0]["reviewedAt"].clone()
}

#[tokio::test]
async fn s4_s5_5_a_rejected_applicant_may_file_again() {
    let app = app();
    let id = ok(
        &app,
        Method::POST,
        "/me/business-application",
        KHOA,
        Some(json!({ "businessName": "Quán", "contact": "0901" })),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    let path = format!("/admin/business-applications/{id}/review");
    let res = send(
        &app,
        Method::POST,
        &path,
        ADMIN,
        Some(json!({ "decision": "reject" })),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/note"]);
    let res = send(
        &app,
        Method::POST,
        &path,
        ADMIN,
        Some(json!({ "decision": "reject", "note": "Chưa có địa chỉ" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["applicant"]["isVerifiedBusiness"], false);

    let mine = ok(&app, Method::GET, "/me/business-application", KHOA, None).await;
    assert_eq!(mine["application"]["status"], "rejected");
    assert_eq!(mine["application"]["reviewNote"], "Chưa có địa chỉ");
    assert_eq!(
        ok(&app, Method::GET, "/me", KHOA, None).await["isVerifiedBusiness"],
        false
    );

    let res = send(
        &app,
        Method::POST,
        "/me/business-application",
        KHOA,
        Some(json!({ "businessName": "Quán", "contact": "0901", "detail": "Số 1 Lê Lợi" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    let mine = ok(&app, Method::GET, "/me/business-application", KHOA, None).await;
    assert_eq!(mine["application"]["status"], "pending");
    assert_eq!(mine["application"]["detail"], "Số 1 Lê Lợi");
}

#[tokio::test]
async fn s4_2_field_rules_and_the_caller_s_standing() {
    let app = app();
    let post = |user: Uuid, body: Value| {
        let app = app.clone();
        async move {
            send(
                &app,
                Method::POST,
                "/me/business-application",
                user,
                Some(body),
            )
            .await
        }
    };
    let res = post(
        KHOA,
        json!({ "businessName": "", "contact": "x".repeat(121), "detail": 1, "placeId": "P1" }),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(
        pointers(&res),
        ["/businessName", "/contact", "/detail", "/placeId"]
    );
    let res = post(
        KHOA,
        json!({ "businessName": "x".repeat(81), "contact": "ok" }),
    )
    .await;
    assert_eq!(pointers(&res), ["/businessName"]);
    let res = post(
        KHOA,
        json!({ "businessName": "Quán", "contact": "ok", "detail": "a\u{0}b" }),
    )
    .await;
    assert_eq!(pointers(&res), ["/detail"]);
    // An unknown place is a field error, before the caller's standing.
    for user in [KHOA, SHOP, NOBODY] {
        let res = post(
            user,
            json!({ "businessName": "Quán", "contact": "ok", "placeId": "p999" }),
        )
        .await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["/placeId"]);
    }
    let good = json!({ "businessName": "Quán", "contact": "ok" });
    assert_problem(
        &post(NOBODY, good.clone()).await,
        ProblemType::ProfileNotFound,
    );
    assert_problem(
        &post(SHOP, good.clone()).await,
        ProblemType::AlreadyVerifiedBusiness,
    );
    assert_eq!(post(KHOA, good).await.status, StatusCode::CREATED);
}

#[tokio::test]
async fn s5_4_query_rules() {
    let app = app();
    let res = get(&app, "/admin/business-applications?status=open", ADMIN).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["?status"]);
    let res = get(&app, "/admin/reports?status=pending", ADMIN).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["?status"]);
}

#[tokio::test]
async fn s5_7_grant_and_revoke_a_business() {
    let app = app();
    let path = format!("/admin/users/{SHOP}/business");
    for _ in 0..2 {
        let res = send(
            &app,
            Method::PUT,
            &path,
            ADMIN,
            Some(json!({ "isVerifiedBusiness": false })),
        )
        .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.json);
        assert_eq!(
            res.json,
            json!({ "userId": SHOP, "isVerifiedBusiness": false })
        );
    }
    // docs/contract/posts.md 4.2: no new promo once revoked.
    let res = send(
        &app,
        Method::POST,
        "/posts",
        SHOP,
        Some(json!({ "body": "x", "kind": "promo" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);
    assert_eq!(
        res.json["type"],
        format!("{TYPE_BASE}not-verified-business")
    );

    let res = send(
        &app,
        Method::PUT,
        &path,
        ADMIN,
        Some(json!({ "isVerifiedBusiness": "no" })),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/isVerifiedBusiness"]);

    let res = send(
        &app,
        Method::PUT,
        &path,
        ADMIN,
        Some(json!({ "isVerifiedBusiness": true, "isAdmin": true })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    let me = ok(&app, Method::GET, "/me", SHOP, None).await;
    assert_eq!(me["isVerifiedBusiness"], true);
    assert_eq!(me["isAdmin"], false);
    promo(&app, SHOP, "Trở lại").await;
}

#[tokio::test]
async fn s5_6_approved_at_is_the_latest_approved_application() {
    let app = app();
    let apply_and_approve = || {
        let app = app.clone();
        async move {
            let id = ok(
                &app,
                Method::POST,
                "/me/business-application",
                KHOA,
                Some(json!({ "businessName": "Quán", "contact": "0901" })),
            )
            .await["id"]
                .as_str()
                .unwrap()
                .to_string();
            ok(
                &app,
                Method::POST,
                &format!("/admin/business-applications/{id}/review"),
                ADMIN,
                Some(json!({ "decision": "approve" })),
            )
            .await["reviewedAt"]
                .clone()
        }
    };
    let approved_at = |list: &Value, user: Uuid| {
        list["businesses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["id"] == json!(user))
            .map(|b| b["approvedAt"].clone())
    };

    let first = apply_and_approve().await;
    let revoke = format!("/admin/users/{KHOA}/business");
    ok(
        &app,
        Method::PUT,
        &revoke,
        ADMIN,
        Some(json!({ "isVerifiedBusiness": false })),
    )
    .await;
    let second = apply_and_approve().await;
    assert_ne!(first, second);
    let list = ok(&app, Method::GET, "/admin/businesses", ADMIN, None).await;
    assert_eq!(approved_at(&list, KHOA), Some(second));

    // Granted through 5.7 without an approved application: `null`.
    ok(
        &app,
        Method::PUT,
        &format!("/admin/users/{LINH}/business"),
        ADMIN,
        Some(json!({ "isVerifiedBusiness": true })),
    )
    .await;
    let list = ok(&app, Method::GET, "/admin/businesses", ADMIN, None).await;
    assert_eq!(approved_at(&list, LINH), Some(Value::Null));
}

#[tokio::test]
async fn s5_6_at_most_200_businesses_by_name_then_id() {
    let Fixture { app, posts, .. } = fixture();
    for n in 0..205u128 {
        posts.insert_profile(Uuid::from_u128(0xb000 + n), &format!("Biz {n:03}"), true);
    }
    let list = ok(&app, Method::GET, "/admin/businesses", ADMIN, None).await;
    let names: Vec<&str> = list["businesses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["displayName"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 200);
    assert_eq!(names.first(), Some(&"Biz 000"));
    assert_eq!(names.last(), Some(&"Biz 199"));
    // "Phở Hoà" sorts after every "Biz …" and is past the limit.
    assert!(!names.contains(&"Phở Hoà"));
}

// ---------- 5.8 / 5.9 reports ----------

async fn report(app: &Router, reporter: Uuid, reported: Uuid, reason: &str) {
    ok(
        app,
        Method::PUT,
        &format!("/me/reports/{reported}"),
        reporter,
        Some(json!({ "reason": reason })),
    )
    .await;
}

async fn suggested(app: &Router, user: Uuid) -> Vec<String> {
    ok(app, Method::GET, "/companions/suggestions", user, None).await["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["userId"].as_str().unwrap().to_string())
        .collect()
}

async fn go_public(app: &Router, user: Uuid, is_public: bool) {
    ok(
        app,
        Method::PUT,
        "/me/companion",
        user,
        Some(json!({ "isPublic": is_public })),
    )
    .await;
}

#[tokio::test]
async fn s5_9_resolve_and_hide_keeps_the_user_out_of_suggestions() {
    let Fixture {
        app, companions, ..
    } = fixture();
    for user in [LINH, TUAN, AN] {
        go_public(&app, user, true).await;
    }
    assert!(suggested(&app, LINH).await.contains(&TUAN.to_string()));
    report(&app, LINH, TUAN, "spam").await;
    report(&app, AN, TUAN, "harassment").await;

    let open = ok(&app, Method::GET, "/admin/reports", ADMIN, None).await;
    let list = open["reports"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    // Newest report first.
    assert_eq!(list[0]["reason"], "harassment");
    assert_eq!(list[0]["reporter"]["id"], json!(AN));
    assert_eq!(
        list[0]["reported"],
        json!({ "id": TUAN, "displayName": "Tuấn", "avatarPath": null, "isVerifiedBusiness": false })
    );
    assert_eq!(list[0]["otherReportCount"], 1);
    assert_eq!(list[0]["reportedHidden"], false);
    assert_eq!(list[0]["status"], "open");
    assert_eq!(
        ok(&app, Method::GET, "/admin/overview", ADMIN, None).await["openReports"],
        2
    );
    let id = list[1]["id"].as_str().unwrap().to_string();
    let path = format!("/admin/reports/{id}/review");

    let res = send(
        &app,
        Method::POST,
        &path,
        ADMIN,
        Some(json!({ "decision": "dismiss", "hideProfile": true })),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/hideProfile"]);

    let res = send(
        &app,
        Method::POST,
        &path,
        ADMIN,
        Some(json!({ "decision": "resolve", "hideProfile": true, "note": "Đã nhắc" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["status"], "resolved");
    assert_eq!(res.json["reportedHidden"], true);
    assert_eq!(res.json["resolutionNote"], "Đã nhắc");
    assert!(res.json["resolvedAt"].as_str().is_some());

    // Hidden from everyone's suggestions, also after turning public off and on again.
    assert!(!suggested(&app, LINH).await.contains(&TUAN.to_string()));
    go_public(&app, TUAN, false).await;
    go_public(&app, TUAN, true).await;
    assert!(!suggested(&app, LINH).await.contains(&TUAN.to_string()));
    assert!(!suggested(&app, AN).await.contains(&TUAN.to_string()));
    // Tuấn still sees his own suggestions.
    assert!(suggested(&app, TUAN).await.contains(&LINH.to_string()));

    assert_problem(
        &send(
            &app,
            Method::POST,
            &path,
            ADMIN,
            Some(json!({ "decision": "dismiss" })),
        )
        .await,
        ProblemType::AlreadyReviewed,
    );
    let resolved = ok(
        &app,
        Method::GET,
        "/admin/reports?status=resolved",
        ADMIN,
        None,
    )
    .await;
    assert_eq!(resolved["reports"][0]["id"], id);

    // Reporting again puts it back to open (section 5.0 `updatedAt`).
    report(&app, LINH, TUAN, "other").await;
    let open = ok(&app, Method::GET, "/admin/reports", ADMIN, None).await;
    assert_eq!(open["reports"][0]["id"], id);
    assert_eq!(open["reports"][0]["status"], "open");
    assert_eq!(open["reports"][0]["resolutionNote"], Value::Null);
    assert!(companions.report_of(LINH, TUAN).is_some());
}

#[tokio::test]
async fn s5_9_hiding_holds_for_a_travel_profile_made_later() {
    let Fixture {
        app, companions, ..
    } = fixture();
    // Khoa has an account but no travel profile yet when he is reported.
    companions.insert_account(KHOA, "Khoa", None);
    go_public(&app, LINH, true).await;
    report(&app, LINH, KHOA, "fake_profile").await;
    let open = ok(&app, Method::GET, "/admin/reports", ADMIN, None).await;
    let id = open["reports"][0]["id"].as_str().unwrap().to_string();
    let res = send(
        &app,
        Method::POST,
        &format!("/admin/reports/{id}/review"),
        ADMIN,
        Some(json!({ "decision": "resolve", "hideProfile": true })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["reportedHidden"], true);

    companions.insert_travel_profile(KHOA, &["culture"], Some("moderate"), None, &[]);
    go_public(&app, KHOA, true).await;
    assert!(!suggested(&app, LINH).await.contains(&KHOA.to_string()));
}

#[tokio::test]
async fn s5_9_dismiss_leaves_the_profile_alone() {
    let app = app();
    for user in [LINH, TUAN] {
        go_public(&app, user, true).await;
    }
    report(&app, LINH, TUAN, "spam").await;
    let open = ok(&app, Method::GET, "/admin/reports", ADMIN, None).await;
    let id = open["reports"][0]["id"].as_str().unwrap().to_string();
    let res = send(
        &app,
        Method::POST,
        &format!("/admin/reports/{id}/review"),
        ADMIN,
        Some(json!({ "decision": "dismiss", "hideProfile": false })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["status"], "dismissed");
    assert_eq!(res.json["reportedHidden"], false);
    assert!(suggested(&app, LINH).await.contains(&TUAN.to_string()));
}

// ---------- 5.10 companion visibility ----------

async fn set_hidden(app: &Router, user: Uuid, body: Value) -> Res {
    send(
        app,
        Method::PUT,
        &format!("/admin/users/{user}/companion-visibility"),
        ADMIN,
        Some(body),
    )
    .await
}

#[tokio::test]
async fn s5_10_unhide_brings_a_hidden_user_back_and_hide_hides_again() {
    let app = app();
    for user in [LINH, TUAN] {
        go_public(&app, user, true).await;
    }
    report(&app, LINH, TUAN, "spam").await;
    let open = ok(&app, Method::GET, "/admin/reports", ADMIN, None).await;
    let id = open["reports"][0]["id"].as_str().unwrap().to_string();
    ok(
        &app,
        Method::POST,
        &format!("/admin/reports/{id}/review"),
        ADMIN,
        Some(json!({ "decision": "resolve", "hideProfile": true })),
    )
    .await;
    assert!(!suggested(&app, LINH).await.contains(&TUAN.to_string()));

    // Sending the same value again changes nothing.
    for _ in 0..2 {
        let res = set_hidden(&app, TUAN, json!({ "hidden": false, "note": "x" })).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.json);
        assert_eq!(res.json, json!({ "userId": TUAN, "hidden": false }));
    }
    assert!(suggested(&app, LINH).await.contains(&TUAN.to_string()));
    // No report changes: it stays resolved, and now shows the user as not hidden.
    let resolved = ok(
        &app,
        Method::GET,
        "/admin/reports?status=resolved",
        ADMIN,
        None,
    )
    .await;
    assert_eq!(resolved["reports"][0]["id"], id);
    assert_eq!(resolved["reports"][0]["reportedHidden"], false);
    let open = ok(&app, Method::GET, "/admin/reports", ADMIN, None).await;
    assert!(open["reports"].as_array().unwrap().is_empty());

    let res = set_hidden(&app, TUAN, json!({ "hidden": true })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json, json!({ "userId": TUAN, "hidden": true }));
    assert!(!suggested(&app, LINH).await.contains(&TUAN.to_string()));
    // Like 5.9: the hidden user still sees their own suggestions.
    assert!(suggested(&app, TUAN).await.contains(&LINH.to_string()));
}

#[tokio::test]
async fn s5_10_hidden_must_be_a_boolean() {
    let app = app();
    for body in [
        json!({}),
        json!({ "hidden": null }),
        json!({ "hidden": "true" }),
        json!({ "hidden": 1 }),
    ] {
        let res = set_hidden(&app, TUAN, body).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["/hidden"]);
    }
    // 6. Fields come before 7. existence.
    let res = set_hidden(&app, Uuid::new_v4(), json!({ "hidden": "no" })).await;
    assert_eq!(pointers(&res), ["/hidden"]);
}

#[tokio::test]
async fn s5_10_unknown_user_is_404_profile_not_found() {
    let app = app();
    for user in [Uuid::new_v4(), NOBODY] {
        let res = set_hidden(&app, user, json!({ "hidden": false })).await;
        assert_problem(&res, ProblemType::ProfileNotFound);
    }
}

// ---------- place reports (4.3, 5.11, 5.12) ----------

async fn report_place(app: &Router, user: Uuid, body: Value) -> Value {
    let res = send(app, Method::POST, "/places/p001/reports", user, Some(body)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    res.json
}

async fn place_reports(app: &Router, status: &str) -> Vec<Value> {
    let path = format!("/admin/place-reports?status={status}");
    ok(app, Method::GET, &path, ADMIN, None).await["reports"]
        .as_array()
        .unwrap()
        .clone()
}

#[tokio::test]
async fn s4_3_a_place_report_reaches_the_admin() {
    let app = app();
    let sent = report_place(
        &app,
        LINH,
        json!({ "reason": "wrong_price", "detail": "  Vé giờ là 80.000đ " }),
    )
    .await;
    assert_eq!(sent["placeId"], "p001");
    assert_eq!(sent["detail"], "Vé giờ là 80.000đ");
    assert_eq!(sent["status"], "open");

    let open = place_reports(&app, "open").await;
    assert_eq!(open.len(), 1);
    assert_eq!(open[0]["id"], sent["id"]);
    assert_eq!(open[0]["reason"], "wrong_price");
    assert_eq!(
        open[0]["place"],
        json!({ "id": "p001", "name": "Chợ Bến Thành" })
    );
    assert_eq!(open[0]["reporter"]["displayName"], "Linh");
    assert_eq!(open[0]["resolvedAt"], Value::Null);

    // Counted on its own, not as a report of a user.
    let overview = ok(&app, Method::GET, "/admin/overview", ADMIN, None).await;
    assert_eq!(overview["openPlaceReports"], 1);
    assert_eq!(overview["openReports"], 0);
    assert!(ok(&app, Method::GET, "/admin/reports", ADMIN, None).await["reports"] == json!([]));
}

#[tokio::test]
async fn s4_3_reporting_again_updates_the_open_report() {
    let app = app();
    let first = report_place(
        &app,
        LINH,
        json!({ "reason": "closed", "detail": "Đã dẹp" }),
    )
    .await;
    // No new note: the old one stays.
    let again = report_place(&app, LINH, json!({ "reason": "closed" })).await;
    assert_eq!(again["id"], first["id"]);
    assert_eq!(again["createdAt"], first["createdAt"]);
    assert_ne!(again["updatedAt"], first["updatedAt"]);
    assert_eq!(again["detail"], "Đã dẹp");
    let noted = report_place(
        &app,
        LINH,
        json!({ "reason": "closed", "detail": "Treo bảng" }),
    )
    .await;
    assert_eq!(noted["detail"], "Treo bảng");
    assert_eq!(place_reports(&app, "open").await.len(), 1);

    // Another reason or another person is another report, newest first.
    report_place(&app, LINH, json!({ "reason": "wrong_hours" })).await;
    report_place(&app, KHOA, json!({ "reason": "closed" })).await;
    let open = place_reports(&app, "open").await;
    assert_eq!(open.len(), 3);
    assert_eq!(open[0]["reporter"]["displayName"], "Khoa");
    assert_eq!(open[2]["id"], first["id"]);
}

#[tokio::test]
async fn s4_3_field_rules_place_and_profile() {
    let app = app();
    for (body, expected) in [
        (json!({}), vec!["/reason"]),
        (json!({ "reason": "spam" }), vec!["/reason"]),
        (json!({ "reason": "other" }), vec!["/detail"]),
        (
            json!({ "reason": "other", "detail": "  " }),
            vec!["/detail"],
        ),
        (
            json!({ "reason": 1, "detail": "x".repeat(501) }),
            vec!["/reason", "/detail"],
        ),
    ] {
        let res = send(&app, Method::POST, "/places/p001/reports", LINH, Some(body)).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), expected);
    }
    let body = Some(json!({ "reason": "closed" }));
    let res = send(
        &app,
        Method::POST,
        "/places/p777/reports",
        LINH,
        body.clone(),
    )
    .await;
    assert_problem(&res, ProblemType::PlaceNotFound);
    let res = send(&app, Method::POST, "/places/p001/reports", NOBODY, body).await;
    assert_problem(&res, ProblemType::ProfileNotFound);
    assert!(place_reports(&app, "open").await.is_empty());
}

#[tokio::test]
async fn s4_3_every_reason_of_the_contract_is_accepted() {
    let app = app();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/contract/admin.md");
    let doc = std::fs::read_to_string(path).unwrap();
    let section = doc.split("### 4.3").nth(1).unwrap();
    let table = section.split("| `reason`            |").nth(1).unwrap();
    let reasons: Vec<&str> = table
        .lines()
        .skip(2)
        .take_while(|l| l.starts_with('|'))
        .map(|l| l.split('`').nth(1).unwrap())
        .collect();
    assert_eq!(reasons.len(), 7);
    for reason in reasons {
        report_place(&app, LINH, json!({ "reason": reason, "detail": "x" })).await;
    }
}

#[tokio::test]
async fn s5_12_a_review_closes_the_report_once() {
    let app = app();
    for (decision, status) in [("resolve", "resolved"), ("dismiss", "dismissed")] {
        let sent = report_place(&app, LINH, json!({ "reason": "closed" })).await;
        let path = format!(
            "/admin/place-reports/{}/review",
            sent["id"].as_str().unwrap()
        );
        let body = Some(json!({ "decision": decision, "note": "Đã xem" }));
        let done = ok(&app, Method::POST, &path, ADMIN, body.clone()).await;
        assert_eq!(done["status"], status);
        assert_eq!(done["resolutionNote"], "Đã xem");
        assert!(done["resolvedAt"].is_string());
        assert!(place_reports(&app, "open").await.is_empty());
        assert_eq!(place_reports(&app, status).await[0]["id"], sent["id"]);
        let res = send(&app, Method::POST, &path, ADMIN, body).await;
        assert_problem(&res, ProblemType::AlreadyReviewed);
        // The next loop reports the same thing again: a closed report does not block it.
    }
    let res = get(&app, "/admin/place-reports?status=nope", ADMIN).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["?status"]);
}

// ---------- 503 / 500 ----------

#[tokio::test]
async fn s2_503_when_no_database_is_configured() {
    // The default store is the Postgres one, and `Db::disabled()` has no pool.
    let state = AppState::new(Db::disabled()).with_auth(JwtVerifier::new(Some(SECRET)));
    let app = build_app(&config(), state);
    for (method, path, body) in every_endpoint() {
        let res = send(&app, method, &path, ADMIN, body).await;
        assert_problem(&res, ProblemType::DatabaseUnavailable);
    }
}

#[tokio::test]
async fn s2_500_never_shows_the_internal_error() {
    let state = AppState::new(Db::disabled())
        .with_admin(Arc::new(Broken))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    let app = build_app(&config(), state);
    for (method, path, body) in every_endpoint() {
        let res = send(&app, method, &path, ADMIN, body).await;
        assert_problem(&res, ProblemType::Internal);
        let text = res.json.to_string();
        assert!(!text.contains("boom"), "{path}: {text}");
        assert!(!text.contains("select"), "{path}: {text}");
    }
}
