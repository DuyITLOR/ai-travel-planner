//! Contract tests for the posts endpoints, following docs/contract/posts.md.
//! Section numbers in the test names point at that file. Posts live in `InMemoryPostStore`
//! and tokens are checked against fixed keys: these tests reach no network.
//! The Postgres permissions themselves are tested by pgTAP (`supabase/tests/database/`).

use std::sync::{Arc, OnceLock};

use atp_api::{
    AppState,
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    config::Config,
    db::Db,
    posts::memory::InMemoryPostStore,
    problem::{ProblemType, TYPE_BASE},
};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode, jwk::JwkSet};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "posts-contract-test-secret-not-a-real-one";
const KID: &str = "test-key";

/// A throwaway P-256 key made for these tests (PKCS#8 DER). Not used anywhere else.
const EC_PRIVATE_DER: &str = "308187020100301306072a8648ce3d020106082a8648ce3d030107046d306b02010104201b0f6bf75d196e1af144b61ab24fc686dda5a24bf1a037c28506bba136f0bbc1a1440342000440ee3f489e0ac8baa630c77eb62889906e9b4cc0292f00788be9746c1fd40fc62de3d711b00111f93ba10ec55ef114056a4d511f8e252cc8b999ed2ab019a35b";
const EC_X: &str = "QO4_SJ4KyLqmMMd-tiiJkG6bTMApLwB4i-l0bB_UD8Y";
const EC_Y: &str = "LePXEbABEfk7oQ7FXvEUBWpNUR-OJSzIuZntKrAZo1s";

const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const SHOP: Uuid = Uuid::from_u128(0x0b7e_1d2c_1111_4222_8333_9444_5555_6666); // verified business
const NO_PROFILE: Uuid = Uuid::from_u128(0x99);

const IMAGE: &str = "2222abcd-3333-4444-8555-66666666ef66";

/// The `n`-th upload of `user`: `<user>/<uuid>.<ext>`, the name the web gives a file.
fn upload(user: Uuid, n: u32, ext: &str) -> String {
    format!("{user}/2222abcd-3333-4444-8555-{n:012x}.{ext}")
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn jwks() -> JwkSet {
    serde_json::from_value(json!({ "keys": [{
        "kty": "EC", "crv": "P-256", "x": EC_X, "y": EC_Y,
        "kid": KID, "alg": "ES256", "use": "sig"
    }]}))
    .unwrap()
}

fn store() -> Arc<InMemoryPostStore> {
    let s = InMemoryPostStore::default();
    s.insert_profile(LINH, "Linh", false);
    s.insert_profile(SHOP, "Phở Hoà", true);
    s.insert_place("p001", "Chợ Bến Thành", "market", "Quận 1");
    s.insert_place("p002", "Bưu điện Thành phố", "landmark", "Quận 1");
    s.insert_place("p003", "Phố đi bộ Nguyễn Huệ", "landmark", "Quận 1");
    Arc::new(s)
}

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

fn app() -> Router {
    let state = AppState::new(Db::disabled())
        .with_posts(store())
        .with_auth(JwtVerifier::new(Some(SECRET)).with_jwks(&jwks()));
    build_app(&config(), state)
}

fn claims(user: Uuid, exp_offset: i64) -> Value {
    let exp = chrono::Utc::now().timestamp() + exp_offset;
    json!({ "sub": user, "aud": AUDIENCE, "exp": exp, "role": "authenticated" })
}

/// What Supabase issues today: ES256 with the project's key id.
fn token(user: Uuid) -> String {
    let mut header = Header::new(Algorithm::ES256);
    header.kid = Some(KID.into());
    encode(
        &header,
        &claims(user, 3600),
        &EncodingKey::from_ec_der(&hex(EC_PRIVATE_DER)),
    )
    .unwrap()
}

fn hs256_token(user: Uuid, exp_offset: i64) -> String {
    encode(
        &Header::default(),
        &claims(user, exp_offset),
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

async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    auth: Option<Uuid>,
    body: Option<Value>,
) -> Res {
    let mut b = Request::builder().method(method).uri(uri);
    if let Some(user) = auth {
        b = b.header("authorization", format!("Bearer {}", token(user)));
    }
    let body = match body {
        Some(v) => {
            b = b.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    send_raw(app, b.body(body).unwrap()).await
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

async fn get(app: &Router, uri: &str, auth: Option<Uuid>) -> Res {
    send(app, Method::GET, uri, auth, None).await
}

async fn post(app: &Router, uri: &str, auth: Uuid, body: Value) -> Res {
    send(app, Method::POST, uri, Some(auth), Some(body)).await
}

async fn patch(app: &Router, uri: &str, auth: Uuid, body: Value) -> Res {
    send(app, Method::PATCH, uri, Some(auth), Some(body)).await
}

async fn new_post(app: &Router, user: Uuid, body: Value) -> Value {
    let res = post(app, "/posts", user, body).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    res.json
}

fn id_of(v: &Value) -> String {
    v["id"].as_str().unwrap().to_string()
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
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/contract/posts.md");
        let doc = std::fs::read_to_string(path).expect("docs/contract/posts.md exists");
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
    let mut in_code: Vec<(String, u16, String)> = ProblemType::POSTS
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

// ---------- section 1: sign-in ----------

#[tokio::test]
async fn s1_es256_token_from_the_project_keys_signs_in() {
    let res = get(&app(), "/me", Some(LINH)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(
        res.json,
        json!({
            "id": LINH, "displayName": "Linh", "bio": null, "avatarPath": null,
            "isVerifiedBusiness": false, "isAdmin": false, "isObserver": false
        })
    );
}

#[tokio::test]
async fn s1_legacy_hs256_token_still_signs_in() {
    let req = Request::get("/me")
        .header(
            "authorization",
            format!("Bearer {}", hs256_token(LINH, 3600)),
        )
        .body(Body::empty())
        .unwrap();
    assert_eq!(send_raw(&app(), req).await.status, StatusCode::OK);
}

#[tokio::test]
async fn s1_unknown_key_expired_or_missing_token_is_401() {
    let app = app();
    let mut header = Header::new(Algorithm::ES256);
    header.kid = Some("another-key".into());
    let unknown_kid = encode(
        &header,
        &claims(LINH, 3600),
        &EncodingKey::from_ec_der(&hex(EC_PRIVATE_DER)),
    )
    .unwrap();
    for token in [unknown_kid, hs256_token(LINH, -10), "not-a-jwt".into()] {
        let req = Request::get("/me")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        let res = send_raw(&app, req).await;
        assert_problem(&res, ProblemType::Unauthenticated);
        assert_eq!(res.headers["www-authenticate"], "Bearer");
    }
    assert_problem(&get(&app, "/me", None).await, ProblemType::Unauthenticated);
}

#[tokio::test]
async fn s1_a_bad_token_on_a_guest_endpoint_is_still_401() {
    let req = Request::get("/posts")
        .header("authorization", "Bearer expired.or.forged")
        .body(Body::empty())
        .unwrap();
    assert_problem(&send_raw(&app(), req).await, ProblemType::Unauthenticated);
}

#[tokio::test]
async fn s1_without_a_database_posts_answer_503() {
    let state = AppState::new(Db::disabled()).with_auth(JwtVerifier::new(Some(SECRET)));
    let app = build_app(&config(), state);
    assert_problem(
        &get(&app, "/posts", None).await,
        ProblemType::DatabaseUnavailable,
    );
}

// ---------- 4.1 GET /posts ----------

#[tokio::test]
async fn s4_1_guest_reads_the_feed_newest_first() {
    let app = app();
    assert_eq!(
        get(&app, "/posts", None).await.json,
        json!({ "posts": [], "nextBefore": null })
    );
    new_post(&app, LINH, json!({ "body": "một" })).await;
    new_post(&app, SHOP, json!({ "body": "hai" })).await;

    let res = get(&app, "/posts", None).await;
    assert_eq!(res.status, StatusCode::OK);
    let bodies: Vec<&str> = res.json["posts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["body"].as_str().unwrap())
        .collect();
    assert_eq!(bodies, ["hai", "một"]);
    assert_eq!(res.json["nextBefore"], Value::Null);
}

#[tokio::test]
async fn s4_1_pages_with_before_and_next_before() {
    let app = app();
    for i in 0..5 {
        new_post(&app, LINH, json!({ "body": format!("bài {i}") })).await;
    }
    let first = get(&app, "/posts?limit=2", None).await;
    assert_eq!(first.json["posts"].as_array().unwrap().len(), 2);
    let next = first.json["nextBefore"].as_str().unwrap().to_string();
    assert_eq!(next, first.json["posts"][1]["createdAt"]);
    assert!(next.ends_with('Z'));

    let second = get(&app, &format!("/posts?limit=2&before={next}"), None).await;
    assert_eq!(second.json["posts"][0]["body"], "bài 2");
    assert_eq!(second.json["posts"][1]["body"], "bài 1");

    let before = second.json["nextBefore"].as_str().unwrap().to_string();
    let last = get(&app, &format!("/posts?limit=2&before={before}"), None).await;
    assert_eq!(last.json["posts"].as_array().unwrap().len(), 1);
    assert_eq!(last.json["nextBefore"], Value::Null);
}

#[tokio::test]
async fn s4_1_filters() {
    let app = app();
    new_post(&app, LINH, json!({ "body": "chữ" })).await;
    new_post(
        &app,
        LINH,
        json!({ "body": "ảnh", "imagePath": format!("{LINH}/{IMAGE}.jpg") }),
    )
    .await;
    new_post(
        &app,
        LINH,
        json!({ "body": "nhiều ảnh", "imagePaths": [upload(LINH, 1, "jpg"), upload(LINH, 2, "png")] }),
    )
    .await;
    new_post(&app, LINH, json!({ "body": "mảng rỗng", "imagePaths": [] })).await;
    new_post(&app, SHOP, json!({ "body": "giảm giá", "kind": "promo" })).await;

    let bodies = |res: Res| -> Vec<String> {
        res.json["posts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["body"].as_str().unwrap().to_string())
            .collect()
    };
    // At least one image.
    assert_eq!(
        bodies(get(&app, "/posts?filter=photos", None).await),
        ["nhiều ảnh", "ảnh"]
    );
    // A new promo waits for an admin: only its author sees it, under `mine`.
    for viewer in [None, Some(LINH), Some(SHOP)] {
        assert_eq!(
            bodies(get(&app, "/posts?filter=promo", viewer).await),
            Vec::<String>::new()
        );
    }
    assert_eq!(
        bodies(get(&app, "/posts?filter=mine", Some(SHOP)).await),
        ["giảm giá"]
    );
    assert_eq!(
        bodies(get(&app, "/posts?filter=mine", Some(LINH)).await),
        ["mảng rỗng", "nhiều ảnh", "ảnh", "chữ"]
    );
    assert_problem(
        &get(&app, "/posts?filter=mine", None).await,
        ProblemType::Unauthenticated,
    );
}

#[tokio::test]
async fn s4_1_bad_query_values_are_400_with_pointers() {
    let res = get(&app(), "/posts?filter=hot&before=2026&limit=0", None).await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["?filter", "?before", "?limit"]);
    let res = get(&app(), "/posts?limit=51", None).await;
    assert_eq!(pointers(&res), ["?limit"]);
}

// ---------- 4.2 POST /posts ----------

#[tokio::test]
async fn s4_2_creates_a_post_with_the_caller_as_author() {
    let app = app();
    let res = post(
        &app,
        "/posts",
        LINH,
        json!({
            "body": "  Cà phê sáng  ",
            "placeId": "p001",
            "imagePath": format!("{LINH}/{IMAGE}.webp"),
            // Set by the server, whatever the client sends.
            "authorId": SHOP, "createdAt": "9999-01-01T00:00:00Z", "id": Uuid::nil(),
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    let p = &res.json;
    assert_ne!(p["id"], json!(Uuid::nil()));
    assert_eq!(p["kind"], "moment");
    assert_eq!(p["status"], "approved");
    assert_eq!(p["reviewNote"], Value::Null);
    assert_eq!(p["body"], "Cà phê sáng");
    // The legacy field is a one-element imagePaths.
    assert_eq!(p["imagePaths"], json!([format!("{LINH}/{IMAGE}.webp")]));
    assert_eq!(p["imagePath"], format!("{LINH}/{IMAGE}.webp"));
    assert_eq!(
        p["author"],
        json!({ "id": LINH, "displayName": "Linh", "avatarPath": null, "isVerifiedBusiness": false })
    );
    assert_eq!(p["place"], json!({ "id": "p001", "name": "Chợ Bến Thành" }));
    assert_eq!(p["likeCount"], 0);
    assert_eq!(p["likedByMe"], false);
    assert_eq!(p["comments"], json!([]));
    assert!(p["createdAt"].as_str().unwrap().starts_with("2026-"));
}

#[tokio::test]
async fn s4_2_promo_needs_a_verified_business() {
    let app = app();
    let res = post(
        &app,
        "/posts",
        LINH,
        json!({ "body": "mua 1 tặng 1", "kind": "promo" }),
    )
    .await;
    assert_problem(&res, ProblemType::NotVerifiedBusiness);
    let res = post(
        &app,
        "/posts",
        SHOP,
        json!({ "body": "mua 1 tặng 1", "kind": "promo", "status": "approved" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED);
    assert_eq!(res.json["author"]["isVerifiedBusiness"], true);
    // A sent `status` is ignored: a promo waits for an admin.
    assert_eq!(res.json["status"], "pending");
    assert_eq!(res.json["reviewNote"], Value::Null);
    assert_eq!(get(&app, "/posts", None).await.json["posts"], json!([]));
}

#[tokio::test]
async fn s4_2_field_rules() {
    let app = app();
    let res = post(
        &app,
        "/posts",
        LINH,
        json!({
            "body": "   ",
            "kind": "ad",
            "placeId": "Q1",
            "imagePath": format!("{SHOP}/{IMAGE}.jpg"),
        }),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/body", "/kind", "/placeId", "/imagePath"]);

    let res = post(&app, "/posts", LINH, json!({ "body": "x".repeat(2001) })).await;
    assert_eq!(pointers(&res), ["/body"]);
    let res = post(&app, "/posts", LINH, json!({ "body": "x".repeat(2000) })).await;
    assert_eq!(res.status, StatusCode::CREATED);

    let res = post(
        &app,
        "/posts",
        LINH,
        json!({ "body": "đi đâu", "placeId": "p999" }),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/placeId"]);

    let res = post(&app, "/posts", LINH, json!(["not", "an", "object"])).await;
    assert_eq!(pointers(&res), [""]);
}

#[tokio::test]
async fn s4_2_body_checks_in_order() {
    let app = app();
    let raw = |ct: Option<&str>, body: String, auth: bool| {
        let mut b = Request::post("/posts");
        if auth {
            b = b.header("authorization", format!("Bearer {}", token(LINH)));
        }
        if let Some(ct) = ct {
            b = b.header("content-type", ct);
        }
        b.body(Body::from(body)).unwrap()
    };
    // Sign-in before anything else.
    let res = send_raw(&app, raw(Some("text/plain"), "{".into(), false)).await;
    assert_problem(&res, ProblemType::Unauthenticated);
    let res = send_raw(&app, raw(Some("text/plain"), "{}".into(), true)).await;
    assert_problem(&res, ProblemType::UnsupportedMediaType);
    let res = send_raw(&app, raw(None, "{}".into(), true)).await;
    assert_problem(&res, ProblemType::UnsupportedMediaType);
    let big = json!({ "body": "x".repeat(17 * 1024) }).to_string();
    let res = send_raw(&app, raw(Some("application/json"), big, true)).await;
    assert_problem(&res, ProblemType::BodyTooLarge);
    let res = send_raw(&app, raw(Some("application/json"), "".into(), true)).await;
    assert_problem(&res, ProblemType::InvalidJson);
    let res = send_raw(
        &app,
        raw(
            Some("Application/JSON; charset=utf-8"),
            r#"{"body":"ok"}"#.into(),
            true,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED);
}

#[tokio::test]
async fn s4_2_up_to_four_images_in_order() {
    let app = app();
    for n in 2..=4 {
        let paths: Vec<String> = (0..n)
            .map(|i| upload(LINH, i, ["jpg", "png", "webp"][i as usize % 3]))
            .collect();
        let p = new_post(&app, LINH, json!({ "body": "ảnh", "imagePaths": paths })).await;
        assert_eq!(p["imagePaths"], json!(paths));
        // The legacy field is the first image.
        assert_eq!(p["imagePath"], json!(paths[0]));
    }
    let p = new_post(&app, LINH, json!({ "body": "không ảnh" })).await;
    assert_eq!(p["imagePaths"], json!([]));
    assert_eq!(p["imagePath"], Value::Null);
    let p = new_post(&app, LINH, json!({ "body": "null", "imagePaths": null })).await;
    assert_eq!(p["imagePaths"], json!([]));

    // The feed shows the same list.
    let feed = get(&app, "/posts?filter=photos", None).await;
    assert_eq!(
        feed.json["posts"][0]["imagePaths"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
}

#[tokio::test]
async fn s4_2_image_paths_rules() {
    let app = app();
    let five: Vec<String> = (0..5).map(|i| upload(LINH, i, "jpg")).collect();
    let res = post(
        &app,
        "/posts",
        LINH,
        json!({ "body": "x", "imagePaths": five }),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/imagePaths"]);

    let one = upload(LINH, 1, "jpg");
    let res = post(
        &app,
        "/posts",
        LINH,
        json!({ "body": "x", "imagePaths": [one, upload(LINH, 2, "png"), one] }),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/imagePaths"]);

    // Another user's folder at index 1.
    let res = post(
        &app,
        "/posts",
        LINH,
        json!({ "body": "x", "imagePaths": [one, upload(SHOP, 2, "jpg")] }),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/imagePaths/1"]);

    // Every broken path is reported: wrong extension, upper case, not a string.
    let res = post(
        &app,
        "/posts",
        LINH,
        json!({ "body": "x", "imagePaths": [
            upload(LINH, 1, "gif"),
            upload(LINH, 2, "jpg"),
            upload(LINH, 3, "jpg").to_uppercase(),
            7,
        ] }),
    )
    .await;
    assert_eq!(
        pointers(&res),
        ["/imagePaths/0", "/imagePaths/2", "/imagePaths/3"]
    );

    let res = post(
        &app,
        "/posts",
        LINH,
        json!({ "body": "x", "imagePaths": one }),
    )
    .await;
    assert_eq!(pointers(&res), ["/imagePaths"]);
}

#[tokio::test]
async fn s4_2_legacy_image_path_and_both_fields() {
    let app = app();
    let legacy = upload(LINH, 9, "png");

    // An empty or missing imagePaths lets the legacy field through.
    let p = new_post(
        &app,
        LINH,
        json!({ "body": "x", "imagePath": legacy, "imagePaths": [] }),
    )
    .await;
    assert_eq!(p["imagePaths"], json!([legacy]));
    let p = new_post(
        &app,
        LINH,
        json!({ "body": "x", "imagePath": null, "imagePaths": [upload(LINH, 1, "jpg")] }),
    )
    .await;
    assert_eq!(p["imagePaths"], json!([upload(LINH, 1, "jpg")]));

    // Both non-empty.
    let res = post(
        &app,
        "/posts",
        LINH,
        json!({ "body": "x", "imagePath": legacy, "imagePaths": [upload(LINH, 1, "jpg")] }),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/imagePath"]);
}

// ---------- 4.3 DELETE /posts/{postId} ----------

#[tokio::test]
async fn s4_3_the_author_deletes_and_gets_the_image_path_back() {
    let app = app();
    let image = format!("{LINH}/{IMAGE}.png");
    let p = new_post(&app, LINH, json!({ "body": "ảnh", "imagePath": image })).await;
    let uri = format!("/posts/{}", id_of(&p));

    assert_problem(
        &send(&app, Method::DELETE, &uri, Some(SHOP), None).await,
        ProblemType::NotPostAuthor,
    );
    let res = send(&app, Method::DELETE, &uri, Some(LINH), None).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(
        res.json,
        json!({ "imagePaths": [image], "imagePath": image })
    );
    assert_eq!(get(&app, "/posts", None).await.json["posts"], json!([]));
    assert_problem(
        &send(&app, Method::DELETE, &uri, Some(LINH), None).await,
        ProblemType::PostNotFound,
    );
}

#[tokio::test]
async fn s4_3_a_malformed_id_is_404() {
    let app = app();
    for id in [
        "abc",
        "6F1C2F9E4F7B4C8E9A510F8A2A3B1C22",
        "{6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22}",
    ] {
        let res = send(
            &app,
            Method::DELETE,
            &format!("/posts/{id}"),
            Some(LINH),
            None,
        )
        .await;
        assert_problem(&res, ProblemType::PostNotFound);
    }
}

#[tokio::test]
async fn s4_3_delete_returns_every_image_path() {
    let app = app();
    let paths: Vec<String> = (0..3).map(|i| upload(LINH, i, "webp")).collect();
    let p = new_post(&app, LINH, json!({ "body": "ba ảnh", "imagePaths": paths })).await;
    let res = send(
        &app,
        Method::DELETE,
        &format!("/posts/{}", id_of(&p)),
        Some(LINH),
        None,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(
        res.json,
        json!({ "imagePaths": paths, "imagePath": paths[0] })
    );

    let p = new_post(&app, LINH, json!({ "body": "không ảnh" })).await;
    let res = send(
        &app,
        Method::DELETE,
        &format!("/posts/{}", id_of(&p)),
        Some(LINH),
        None,
    )
    .await;
    assert_eq!(res.json, json!({ "imagePaths": [], "imagePath": null }));
}

// ---------- 4.4 likes ----------

#[tokio::test]
async fn s4_4_like_and_unlike_are_idempotent() {
    let app = app();
    let p = new_post(&app, LINH, json!({ "body": "thích không" })).await;
    let uri = format!("/posts/{}/like", id_of(&p));
    for _ in 0..2 {
        let res = send(&app, Method::PUT, &uri, Some(SHOP), None).await;
        assert_eq!(res.status, StatusCode::NO_CONTENT);
    }
    let feed = get(&app, "/posts", Some(SHOP)).await;
    assert_eq!(feed.json["posts"][0]["likeCount"], 1);
    assert_eq!(feed.json["posts"][0]["likedByMe"], true);
    assert_eq!(
        get(&app, "/posts", Some(LINH)).await.json["posts"][0]["likedByMe"],
        false
    );
    assert_eq!(
        get(&app, "/posts", None).await.json["posts"][0]["likedByMe"],
        false
    );

    for _ in 0..2 {
        let res = send(&app, Method::DELETE, &uri, Some(SHOP), None).await;
        assert_eq!(res.status, StatusCode::NO_CONTENT);
    }
    assert_eq!(
        get(&app, "/posts", None).await.json["posts"][0]["likeCount"],
        0
    );

    let missing = format!("/posts/{}/like", Uuid::new_v4());
    assert_problem(
        &send(&app, Method::PUT, &missing, Some(SHOP), None).await,
        ProblemType::PostNotFound,
    );
    assert_problem(
        &send(&app, Method::PUT, &uri, None, None).await,
        ProblemType::Unauthenticated,
    );
}

// ---------- 4.5 / 4.6 comments ----------

#[tokio::test]
async fn s4_5_comments_appear_oldest_first() {
    let app = app();
    let p = new_post(&app, LINH, json!({ "body": "bình luận đi" })).await;
    let uri = format!("/posts/{}/comments", id_of(&p));
    let c = post(&app, &uri, SHOP, json!({ "body": "  đẹp  " })).await;
    assert_eq!(c.status, StatusCode::CREATED, "{}", c.json);
    assert_eq!(c.json["body"], "đẹp");
    assert_eq!(c.json["postId"], p["id"]);
    assert_eq!(
        c.json["author"],
        json!({ "id": SHOP, "displayName": "Phở Hoà", "avatarPath": null, "isVerifiedBusiness": true })
    );
    post(&app, &uri, LINH, json!({ "body": "cảm ơn" })).await;

    let comments = &get(&app, "/posts", None).await.json["posts"][0]["comments"];
    assert_eq!(comments[0]["body"], "đẹp");
    assert_eq!(comments[1]["body"], "cảm ơn");
}

#[tokio::test]
async fn s4_5_rules() {
    let app = app();
    let p = new_post(&app, LINH, json!({ "body": "x" })).await;
    let uri = format!("/posts/{}/comments", id_of(&p));
    assert_eq!(
        pointers(&post(&app, &uri, LINH, json!({ "body": "" })).await),
        ["/body"]
    );
    assert_eq!(
        pointers(&post(&app, &uri, LINH, json!({ "body": "x".repeat(501) })).await),
        ["/body"]
    );
    // Fields before the path id: a bad body on a missing post is still 400.
    let missing = format!("/posts/{}/comments", Uuid::new_v4());
    assert_problem(
        &post(&app, &missing, LINH, json!({})).await,
        ProblemType::Validation,
    );
    assert_problem(
        &post(&app, &missing, LINH, json!({ "body": "ok" })).await,
        ProblemType::PostNotFound,
    );
}

#[tokio::test]
async fn s4_6_only_the_author_deletes_a_comment() {
    let app = app();
    let p = new_post(&app, LINH, json!({ "body": "x" })).await;
    let c = post(
        &app,
        &format!("/posts/{}/comments", id_of(&p)),
        SHOP,
        json!({ "body": "hi" }),
    )
    .await;
    let uri = format!("/comments/{}", id_of(&c.json));

    // Not even the post's author.
    assert_problem(
        &send(&app, Method::DELETE, &uri, Some(LINH), None).await,
        ProblemType::NotCommentAuthor,
    );
    let res = send(&app, Method::DELETE, &uri, Some(SHOP), None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert_problem(
        &send(&app, Method::DELETE, &uri, Some(SHOP), None).await,
        ProblemType::CommentNotFound,
    );
}

// ---------- 4.10 posts not approved yet ----------

#[tokio::test]
async fn s4_10_others_pending_posts_do_not_exist() {
    let app = app();
    let promo = new_post(&app, SHOP, json!({ "body": "giảm giá", "kind": "promo" })).await;
    assert_eq!(promo["status"], "pending");
    let id = id_of(&promo);
    let like = format!("/posts/{id}/like");
    let comments = format!("/posts/{id}/comments");

    for method in [Method::PUT, Method::DELETE] {
        assert_problem(
            &send(&app, method, &like, Some(LINH), None).await,
            ProblemType::PostNotFound,
        );
    }
    assert_problem(
        &post(&app, &comments, LINH, json!({ "body": "hay" })).await,
        ProblemType::PostNotFound,
    );
    assert_problem(
        &send(
            &app,
            Method::DELETE,
            &format!("/posts/{id}"),
            Some(LINH),
            None,
        )
        .await,
        ProblemType::PostNotFound,
    );

    // The author likes, comments on and deletes it at any status.
    let res = send(&app, Method::PUT, &like, Some(SHOP), None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    let res = post(&app, &comments, SHOP, json!({ "body": "ghé nhé" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.json);
    let mine = get(&app, "/posts?filter=mine", Some(SHOP)).await;
    assert_eq!(mine.json["posts"][0]["likeCount"], 1);
    assert_eq!(mine.json["posts"][0]["comments"][0]["body"], "ghé nhé");
    let res = send(
        &app,
        Method::DELETE,
        &format!("/posts/{id}"),
        Some(SHOP),
        None,
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
}

// ---------- 4.7 mentioned places ----------

#[tokio::test]
async fn s4_7_counts_tagged_places() {
    let app = app();
    for place in ["p002", "p001", "p002", "p003", "p001", "p002"] {
        new_post(&app, LINH, json!({ "body": "đi chơi", "placeId": place })).await;
    }
    new_post(&app, LINH, json!({ "body": "ở nhà" })).await;
    // A pending promo is not counted.
    for _ in 0..4 {
        new_post(
            &app,
            SHOP,
            json!({ "body": "giảm giá", "kind": "promo", "placeId": "p003" }),
        )
        .await;
    }

    let res = get(&app, "/posts/mentioned-places?limit=2", None).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(
        res.json,
        json!({ "places": [
            { "id": "p002", "name": "Bưu điện Thành phố", "category": "landmark", "district": "Quận 1", "count": 3 },
            { "id": "p001", "name": "Chợ Bến Thành", "category": "market", "district": "Quận 1", "count": 2 },
        ]})
    );
    let res = get(&app, "/posts/mentioned-places?limit=21", None).await;
    assert_eq!(pointers(&res), ["?limit"]);
}

// ---------- 4.8 GET /me ----------

#[tokio::test]
async fn s4_8_profile() {
    let res = get(&app(), "/me", Some(SHOP)).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(
        res.json,
        json!({
            "id": SHOP, "displayName": "Phở Hoà", "bio": null, "avatarPath": null,
            "isVerifiedBusiness": true, "isAdmin": false, "isObserver": false
        })
    );
    let head = send(&app(), Method::HEAD, "/me", Some(SHOP), None).await;
    assert_eq!(head.status, StatusCode::OK);
    assert_problem(
        &get(&app(), "/me", Some(NO_PROFILE)).await,
        ProblemType::ProfileNotFound,
    );
}

// ---------- 4.9 PATCH /me ----------

#[tokio::test]
async fn s4_9_changes_only_the_fields_sent() {
    let app = app();
    let avatar = upload(LINH, 4, "jpg");

    let res = patch(
        &app,
        "/me",
        LINH,
        json!({ "displayName": "  Linh Nguyễn  " }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(
        res.json,
        json!({
            "id": LINH, "displayName": "Linh Nguyễn", "bio": null, "avatarPath": null,
            "isVerifiedBusiness": false, "isAdmin": false, "isObserver": false
        })
    );

    let res = patch(
        &app,
        "/me",
        LINH,
        json!({ "bio": "  Mê cà phê sáng.\nĐi bộ nhiều.  ", "avatarPath": avatar }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["displayName"], "Linh Nguyễn");
    assert_eq!(res.json["bio"], "Mê cà phê sáng.\nĐi bộ nhiều.");
    assert_eq!(res.json["avatarPath"], avatar);

    // An empty object changes nothing; unknown and server-owned fields are ignored.
    let before = get(&app, "/me", Some(LINH)).await.json;
    for body in [
        json!({}),
        json!({ "id": SHOP, "isVerifiedBusiness": true, "isAdmin": true, "nickname": "L" }),
    ] {
        let res = patch(&app, "/me", LINH, body).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.json);
        assert_eq!(res.json, before);
    }
    assert_eq!(get(&app, "/me", Some(LINH)).await.json, before);

    // A blank bio is stored as null; a null avatar removes it.
    let res = patch(
        &app,
        "/me",
        LINH,
        json!({ "bio": "  \n ", "avatarPath": null }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["bio"], Value::Null);
    assert_eq!(res.json["avatarPath"], Value::Null);
    assert_eq!(res.json["displayName"], "Linh Nguyễn");
    let res = patch(&app, "/me", LINH, json!({ "bio": "Có lại" })).await;
    assert_eq!(res.json["bio"], "Có lại");
    let res = patch(&app, "/me", LINH, json!({ "bio": null })).await;
    assert_eq!(res.json["bio"], Value::Null);
    assert_eq!(get(&app, "/me", Some(LINH)).await.json, res.json);
}

#[tokio::test]
async fn s3_author_shows_the_current_name_and_avatar() {
    let app = app();
    let avatar = upload(LINH, 4, "png");
    let p = new_post(&app, LINH, json!({ "body": "trước khi đổi" })).await;
    let uri = format!("/posts/{}/comments", id_of(&p));
    post(&app, &uri, LINH, json!({ "body": "của Linh" })).await;
    post(&app, &uri, SHOP, json!({ "body": "của quán" })).await;

    let res = patch(
        &app,
        "/me",
        LINH,
        json!({ "displayName": "Linh N.", "avatarPath": avatar }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);

    let linh = json!({
        "id": LINH, "displayName": "Linh N.", "avatarPath": avatar, "isVerifiedBusiness": false
    });
    let feed = get(&app, "/posts", None).await.json;
    let post0 = &feed["posts"][0];
    assert_eq!(post0["author"], linh);
    assert_eq!(post0["comments"][0]["author"], linh);
    assert_eq!(post0["comments"][1]["author"]["avatarPath"], Value::Null);

    // New posts and comments carry it too.
    let p = new_post(&app, LINH, json!({ "body": "sau khi đổi" })).await;
    assert_eq!(p["author"], linh);
    let c = post(
        &app,
        &format!("/posts/{}/comments", id_of(&p)),
        LINH,
        json!({ "body": "hi" }),
    )
    .await;
    assert_eq!(c.json["author"], linh);
}

#[tokio::test]
async fn s4_9_field_rules() {
    let app = app();
    let cases = [
        (json!({ "displayName": null }), "/displayName"),
        (json!({ "displayName": "" }), "/displayName"),
        (json!({ "displayName": "   " }), "/displayName"),
        (json!({ "displayName": "x".repeat(41) }), "/displayName"),
        (json!({ "displayName": 7 }), "/displayName"),
        (json!({ "bio": "ệ".repeat(161) }), "/bio"),
        (json!({ "bio": ["a"] }), "/bio"),
        (
            json!({ "avatarPath": upload(SHOP, 1, "jpg") }),
            "/avatarPath",
        ),
        (
            json!({ "avatarPath": upload(LINH, 1, "gif") }),
            "/avatarPath",
        ),
        (
            json!({ "avatarPath": upload(LINH, 1, "jpg").to_uppercase() }),
            "/avatarPath",
        ),
        (
            json!({ "avatarPath": format!("{LINH}/avatar.jpg") }),
            "/avatarPath",
        ),
        (json!({ "avatarPath": "" }), "/avatarPath"),
    ];
    for (body, pointer) in cases {
        let res = patch(&app, "/me", LINH, body.clone()).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), [pointer], "{body}");
    }

    // Every broken field is reported, and nothing is saved.
    let res = patch(
        &app,
        "/me",
        LINH,
        json!({
            "displayName": "x".repeat(41),
            "bio": "x".repeat(161),
            "avatarPath": upload(SHOP, 1, "jpg"),
        }),
    )
    .await;
    assert_eq!(pointers(&res), ["/displayName", "/bio", "/avatarPath"]);
    let res = patch(
        &app,
        "/me",
        LINH,
        json!({ "displayName": "Mới", "bio": "x".repeat(161) }),
    )
    .await;
    assert_eq!(pointers(&res), ["/bio"]);
    assert_eq!(
        get(&app, "/me", Some(LINH)).await.json["displayName"],
        "Linh"
    );

    // The limits themselves are allowed (characters, not bytes).
    let res = patch(
        &app,
        "/me",
        LINH,
        json!({ "displayName": "ệ".repeat(40), "bio": "ệ".repeat(160) }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);

    let res = patch(&app, "/me", LINH, json!(["not", "an", "object"])).await;
    assert_eq!(pointers(&res), [""]);
}

#[tokio::test]
async fn s4_9_sign_in_profile_and_body_checks() {
    let app = app();
    let res = send(
        &app,
        Method::PATCH,
        "/me",
        None,
        Some(json!({ "displayName": "Ai" })),
    )
    .await;
    assert_problem(&res, ProblemType::Unauthenticated);
    assert_eq!(res.headers["www-authenticate"], "Bearer");

    assert_problem(
        &patch(&app, "/me", NO_PROFILE, json!({ "displayName": "Ai" })).await,
        ProblemType::ProfileNotFound,
    );
    assert_problem(
        &patch(&app, "/me", NO_PROFILE, json!({})).await,
        ProblemType::ProfileNotFound,
    );
    // Fields are checked before the profile is looked up.
    assert_problem(
        &patch(&app, "/me", NO_PROFILE, json!({ "displayName": null })).await,
        ProblemType::Validation,
    );

    let raw = |ct: Option<&str>, body: String, auth: bool| {
        let mut b = Request::patch("/me");
        if auth {
            b = b.header("authorization", format!("Bearer {}", token(LINH)));
        }
        if let Some(ct) = ct {
            b = b.header("content-type", ct);
        }
        b.body(Body::from(body)).unwrap()
    };
    let res = send_raw(&app, raw(Some("text/plain"), "{".into(), false)).await;
    assert_problem(&res, ProblemType::Unauthenticated);
    let res = send_raw(&app, raw(Some("text/plain"), "{}".into(), true)).await;
    assert_problem(&res, ProblemType::UnsupportedMediaType);
    let res = send_raw(&app, raw(None, "{}".into(), true)).await;
    assert_problem(&res, ProblemType::UnsupportedMediaType);
    let big = json!({ "bio": "x".repeat(17 * 1024) }).to_string();
    let res = send_raw(&app, raw(Some("application/json"), big, true)).await;
    assert_problem(&res, ProblemType::BodyTooLarge);
    let res = send_raw(&app, raw(Some("application/json"), "".into(), true)).await;
    assert_problem(&res, ProblemType::InvalidJson);
    let res = send_raw(
        &app,
        raw(
            Some("application/json; charset=utf-8"),
            r#"{"displayName":"Linh"}"#.into(),
            true,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK);
}

// ---------- methods ----------

#[tokio::test]
async fn other_methods_are_405_with_allow() {
    let app = app();
    let cases = [
        (Method::DELETE, "/posts".to_string(), "GET, HEAD, POST"),
        (Method::GET, format!("/posts/{}", Uuid::new_v4()), "DELETE"),
        (
            Method::POST,
            format!("/posts/{}/like", Uuid::new_v4()),
            "PUT, DELETE",
        ),
        (
            Method::GET,
            format!("/comments/{}", Uuid::new_v4()),
            "DELETE",
        ),
        (Method::POST, "/me".to_string(), "GET, HEAD, PATCH"),
        (Method::PUT, "/me".to_string(), "GET, HEAD, PATCH"),
        (Method::DELETE, "/me".to_string(), "GET, HEAD, PATCH"),
    ];
    for (method, uri, allow) in cases {
        let res = send(&app, method, &uri, Some(LINH), None).await;
        assert_problem(&res, ProblemType::MethodNotAllowed);
        assert_eq!(res.headers["allow"], allow, "{uri}");
    }
}

// ---------- journeys (sections 3, 4.2) ----------

/// Linh has checked in at p001 and p003, not at p002.
fn journey_app() -> (Router, Arc<InMemoryPostStore>) {
    let posts = store();
    posts.insert_visit(LINH, "p001");
    posts.insert_visit(LINH, "p003");
    let state = AppState::new(Db::disabled())
        .with_posts(posts.clone())
        .with_auth(JwtVerifier::new(Some(SECRET)).with_jwks(&jwks()));
    (build_app(&config(), state), posts)
}

#[tokio::test]
async fn s4_2_a_journey_keeps_the_order_and_guests_read_it() {
    let (app, _) = journey_app();
    let p = new_post(
        &app,
        LINH,
        json!({ "body": "đi chơi", "journeyPlaceIds": ["p003", "p001"] }),
    )
    .await;
    let feed = get(&app, "/posts", None).await;
    assert_eq!(feed.json["posts"][0]["journey"], p["journey"]);

    let stops = p["journey"]["stops"].as_array().unwrap();
    let ids: Vec<&str> = stops.iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["p003", "p001"]);
    assert_eq!(stops[1]["name"], "Chợ Bến Thành");
    assert_eq!(stops[1]["district"], "Quận 1");
    assert!(stops[1]["lat"].is_f64() && stops[1]["lon"].is_f64());
    // Section 3: no visit time and no note, only these fields.
    let mut fields: Vec<&String> = stops[0].as_object().unwrap().keys().collect();
    fields.sort();
    assert_eq!(fields, ["district", "id", "lat", "lon", "name"]);
}

#[tokio::test]
async fn s4_2_a_post_without_a_journey_has_null() {
    let (app, _) = journey_app();
    for body in [
        json!({ "body": "x" }),
        json!({ "body": "x", "journeyPlaceIds": null }),
        json!({ "body": "x", "journeyPlaceIds": [] }),
    ] {
        let p = new_post(&app, LINH, body).await;
        assert_eq!(p.get("journey"), Some(&Value::Null));
    }
}

#[tokio::test]
async fn s4_2_journey_rules() {
    let (app, _) = journey_app();
    let too_many: Vec<String> = (0..201).map(|i| format!("p{i:03}")).collect();
    for (ids, at) in [
        (json!("p001"), vec!["/journeyPlaceIds"]),
        (json!(["p001"]), vec!["/journeyPlaceIds"]),
        (json!(too_many), vec!["/journeyPlaceIds"]),
        (json!(["p001", "p003", "p001"]), vec!["/journeyPlaceIds"]),
        (
            json!(["p1", "p001", 3]),
            vec!["/journeyPlaceIds/0", "/journeyPlaceIds/2"],
        ),
        // p002 exists but Linh never checked in there; p999 does not exist.
        (json!(["p001", "p002"]), vec!["/journeyPlaceIds"]),
        (json!(["p001", "p999"]), vec!["/journeyPlaceIds"]),
    ] {
        let res = post(
            &app,
            "/posts",
            LINH,
            json!({ "body": "x", "journeyPlaceIds": ids }),
        )
        .await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), at, "{ids}");
    }
    // Linh's visits are not the shop's.
    let res = post(
        &app,
        "/posts",
        SHOP,
        json!({ "body": "x", "journeyPlaceIds": ["p001", "p003"] }),
    )
    .await;
    assert_problem(&res, ProblemType::Validation);
    assert_eq!(pointers(&res), ["/journeyPlaceIds"]);
    let feed = get(&app, "/posts", None).await;
    assert_eq!(feed.json["posts"], json!([]), "nothing was stored");
}

#[tokio::test]
async fn s3_a_journey_left_with_one_place_is_null() {
    let (app, posts) = journey_app();
    new_post(
        &app,
        LINH,
        json!({ "body": "x", "journeyPlaceIds": ["p001", "p003"] }),
    )
    .await;
    posts.remove_place("p003");
    let feed = get(&app, "/posts", None).await;
    assert_eq!(feed.json["posts"][0]["journey"], Value::Null);
}
