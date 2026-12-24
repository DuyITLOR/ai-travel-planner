//! Contract tests for the read-only observer, docs/contract/admin.md (introduction, section 2 step
//! 2, section 5: every `GET /admin/*` accepts an observer, every write stays admin-only) and
//! posts.md section 3 (`isObserver` of Profile). Section numbers in the test
//! names point at admin.md. Profiles and both flags live in `InMemoryPostStore` (read by
//! `InMemoryAdminStore`), conversations in `InMemoryTraceStore`, sessions and log lines in their
//! in-memory stores; tokens are checked against a fixed secret. No network, no database, no LLM.

use std::sync::{Arc, OnceLock};

use atp_api::{
    AppState,
    admin::store::InMemoryAdminStore,
    agent::trace_store::InMemoryTraceStore,
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    companions::store::InMemoryCompanionStore,
    config::Config,
    db::Db,
    logs::store::InMemoryLogStore,
    posts::memory::InMemoryPostStore,
    problem::{ProblemType, TYPE_BASE},
    sessions::store::InMemorySessionStore,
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

const SECRET: &str = "admin-observer-test-secret-not-a-real-one";

const ADMIN: Uuid = Uuid::from_u128(0xad00_0000_0000_4000_8000_0000_0000_0001);
/// `is_observer` only.
const OBSERVER: Uuid = Uuid::from_u128(0x0b5e_0000_0000_4000_8000_0000_0000_0002);
/// Both flags.
const BOTH: Uuid = Uuid::from_u128(0x0b5e_0000_0000_4000_8000_0000_0000_0003);
/// Neither flag.
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
/// A valid token whose account has no `profiles` row.
const NOBODY: Uuid = Uuid::from_u128(0x99);

const CONVERSATION: Uuid = Uuid::from_u128(0x5b1f_8f0e_2c6a_4d7e_9a43_0f6c_2d1e_8b77);

fn app() -> Router {
    let posts = InMemoryPostStore::default();
    posts.insert_profile(ADMIN, "Quản trị", false);
    posts.set_admin(ADMIN, true);
    posts.insert_profile(OBSERVER, "Quan sát", false);
    posts.set_observer(OBSERVER, true);
    posts.insert_profile(BOTH, "Cả hai", false);
    posts.set_admin(BOTH, true);
    posts.set_observer(BOTH, true);
    posts.insert_profile(LINH, "Linh", false);
    let posts = Arc::new(posts);
    let companions = Arc::new(InMemoryCompanionStore::default());
    let admin = Arc::new(InMemoryAdminStore::new(posts.clone(), companions.clone()));
    let traces = InMemoryTraceStore::default().with_conversation(
        LINH,
        CONVERSATION,
        "Mai đi bảo tàng",
        Some("Linh"),
    );
    let state = AppState::new(Db::disabled())
        .with_posts(posts)
        .with_companions(companions)
        .with_admin(admin)
        .with_traces(Arc::new(traces))
        .with_sessions(Arc::new(InMemorySessionStore::default()))
        .with_logs(Arc::new(InMemoryLogStore::default()))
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

// ---------- request helper ----------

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
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Res {
        status: parts.status,
        json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

async fn get(app: &Router, path: &str, user: Uuid) -> Res {
    send(app, Method::GET, path, user, None).await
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

fn assert_problem(res: &Res, kind: ProblemType, what: &str) {
    let slug = kind.slug();
    let (status, title) = contract_row(slug);
    assert_eq!(res.status.as_u16(), status, "{what}: {slug}: {}", res.json);
    assert_eq!(res.json["type"], format!("{TYPE_BASE}{slug}"), "{what}");
    assert_eq!(res.json["title"], title.as_str(), "{what}");
}

/// The six read-only endpoints of 5.13-5.18.
fn observability() -> Vec<String> {
    vec![
        "/admin/agent-conversations".into(),
        format!("/admin/agent-conversations/{CONVERSATION}"),
        "/admin/agent-metrics".into(),
        "/admin/alerts".into(),
        "/admin/plan-sessions".into(),
        "/admin/logs".into(),
    ]
}

/// The read-only endpoints of 5.1-5.12 (each `GET`), with the query values the admin pages use.
fn review_reads() -> Vec<String> {
    vec![
        "/admin/overview".into(),
        "/admin/posts".into(),
        "/admin/posts?status=approved".into(),
        "/admin/posts?status=rejected".into(),
        "/admin/business-applications".into(),
        "/admin/business-applications?status=approved".into(),
        "/admin/business-applications?status=rejected".into(),
        "/admin/businesses".into(),
        "/admin/reports".into(),
        "/admin/reports?status=resolved".into(),
        "/admin/reports?status=dismissed".into(),
        "/admin/place-reports".into(),
        "/admin/place-reports?status=resolved".into(),
        format!("/admin/place-reports?conversationId={CONVERSATION}"),
    ]
}

/// Every `GET /admin/*` of section 5: an admin or an observer.
fn every_read() -> Vec<String> {
    let mut all = review_reads();
    all.extend(observability());
    all
}

/// Every write of section 5 (5.3, 5.5, 5.7, 5.9, 5.10, 5.12): admin only. Each with a body that
/// is valid, so only step 2 can refuse it.
fn every_write() -> Vec<(Method, String, Value)> {
    let id = Uuid::new_v4();
    vec![
        (
            Method::POST,
            format!("/admin/posts/{id}/review"),
            json!({ "decision": "approve" }),
        ),
        (
            Method::POST,
            format!("/admin/business-applications/{id}/review"),
            json!({ "decision": "approve" }),
        ),
        (
            Method::PUT,
            format!("/admin/users/{LINH}/business"),
            json!({ "isVerifiedBusiness": true }),
        ),
        (
            Method::PUT,
            format!("/admin/users/{LINH}/companion-visibility"),
            json!({ "hidden": true }),
        ),
        (
            Method::POST,
            format!("/admin/reports/{id}/review"),
            json!({ "decision": "dismiss" }),
        ),
        (
            Method::POST,
            format!("/admin/place-reports/{id}/review"),
            json!({ "decision": "dismiss" }),
        ),
    ]
}

// ---------- section 5: who may call ----------

#[tokio::test]
async fn s5_an_observer_reads_every_admin_get() {
    let app = app();
    for path in every_read() {
        for user in [OBSERVER, ADMIN, BOTH] {
            let res = get(&app, &path, user).await;
            assert_eq!(res.status, StatusCode::OK, "{path} as {user}: {}", res.json);
        }
    }
}

#[tokio::test]
async fn s5_an_observer_sees_what_an_admin_sees() {
    let app = app();
    // A pending application, so the lists are not empty; `contact` shows to an observer too.
    let filed = send(
        &app,
        Method::POST,
        "/me/business-application",
        LINH,
        Some(json!({ "businessName": "Cà phê Phố Cũ", "contact": "0901 234 567" })),
    )
    .await;
    assert_eq!(filed.status, StatusCode::CREATED, "{}", filed.json);
    for path in review_reads() {
        let as_admin = get(&app, &path, ADMIN).await;
        let as_observer = get(&app, &path, OBSERVER).await;
        assert_eq!(
            as_observer.status,
            StatusCode::OK,
            "{path}: {}",
            as_observer.json
        );
        assert_eq!(as_observer.json, as_admin.json, "{path}");
    }
    let list = get(&app, "/admin/business-applications", OBSERVER)
        .await
        .json;
    assert_eq!(list["applications"][0]["contact"], "0901 234 567");
    assert_eq!(
        get(&app, "/admin/overview", OBSERVER).await.json["pendingApplications"],
        1
    );
}

#[tokio::test]
async fn s5_an_observer_gets_not_admin_from_every_admin_write() {
    let app = app();
    for (method, path, body) in every_write() {
        let res = send(&app, method.clone(), &path, OBSERVER, Some(body)).await;
        assert_problem(&res, ProblemType::NotAdmin, &format!("{method} {path}"));
    }
}

#[tokio::test]
async fn s5_an_observer_changes_nothing() {
    let app = app();
    let filed = send(
        &app,
        Method::POST,
        "/me/business-application",
        LINH,
        Some(json!({ "businessName": "Quán", "contact": "0901" })),
    )
    .await;
    assert_eq!(filed.status, StatusCode::CREATED, "{}", filed.json);
    let application = filed.json["id"].as_str().unwrap().to_string();

    let before: Vec<Value> = {
        let mut v = Vec::new();
        for path in review_reads() {
            v.push(get(&app, &path, ADMIN).await.json);
        }
        v
    };

    // An existing pending application: still refused at step 2, before the id and the state.
    let res = send(
        &app,
        Method::POST,
        &format!("/admin/business-applications/{application}/review"),
        OBSERVER,
        Some(json!({ "decision": "approve" })),
    )
    .await;
    assert_problem(&res, ProblemType::NotAdmin, "review an application");
    for (method, path, body) in every_write() {
        let res = send(&app, method.clone(), &path, OBSERVER, Some(body)).await;
        assert_problem(&res, ProblemType::NotAdmin, &format!("{method} {path}"));
    }

    let mut after = Vec::new();
    for path in review_reads() {
        after.push(get(&app, &path, ADMIN).await.json);
    }
    assert_eq!(after, before);
    let me = get(&app, "/me", LINH).await.json;
    assert_eq!(me["isVerifiedBusiness"], false);
}

#[tokio::test]
async fn s5_an_admin_keeps_every_write() {
    let app = app();
    let filed = send(
        &app,
        Method::POST,
        "/me/business-application",
        LINH,
        Some(json!({ "businessName": "Quán", "contact": "0901" })),
    )
    .await;
    let application = filed.json["id"].as_str().unwrap().to_string();
    for user in [ADMIN, BOTH] {
        let res = send(
            &app,
            Method::PUT,
            &format!("/admin/users/{LINH}/business"),
            user,
            Some(json!({ "isVerifiedBusiness": false })),
        )
        .await;
        assert_eq!(res.status, StatusCode::OK, "as {user}: {}", res.json);
    }
    let res = send(
        &app,
        Method::POST,
        &format!("/admin/business-applications/{application}/review"),
        ADMIN,
        Some(json!({ "decision": "approve" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["status"], "approved");
    assert_eq!(
        get(&app, "/me", LINH).await.json["isVerifiedBusiness"],
        true
    );
}

#[tokio::test]
async fn s2_2_neither_admin_nor_observer_gets_not_admin_from_every_admin_endpoint() {
    let app = app();
    for user in [LINH, NOBODY] {
        for path in every_read() {
            let res = get(&app, &path, user).await;
            assert_problem(
                &res,
                ProblemType::NotAdmin,
                &format!("GET {path} as {user}"),
            );
        }
        for (method, path, body) in every_write() {
            let res = send(&app, method.clone(), &path, user, Some(body)).await;
            assert_problem(
                &res,
                ProblemType::NotAdmin,
                &format!("{method} {path} as {user}"),
            );
        }
    }
}

#[tokio::test]
async fn s2_2_comes_before_the_query_and_the_path_id() {
    let app = app();
    for path in [
        "/admin/agent-conversations?limit=0".to_string(),
        "/admin/agent-conversations/not-a-uuid".to_string(),
        format!("/admin/agent-conversations/{}", Uuid::new_v4()),
        "/admin/agent-metrics?hours=0".to_string(),
        "/admin/plan-sessions?hours=0".to_string(),
        "/admin/logs?level=DEBUG".to_string(),
        "/admin/posts?status=bogus".to_string(),
        "/admin/business-applications?status=bogus".to_string(),
        "/admin/reports?status=bogus".to_string(),
        "/admin/place-reports?conversationId=not-a-uuid".to_string(),
    ] {
        assert_problem(
            &get(&app, &path, LINH).await,
            ProblemType::NotAdmin,
            &format!("{path} as a member"),
        );
    }
    // The observer passes step 2 and reaches the checks after it.
    for path in [
        "/admin/agent-metrics?hours=0",
        "/admin/posts?status=bogus",
        "/admin/business-applications?status=bogus",
        "/admin/reports?status=bogus",
        "/admin/place-reports?conversationId=not-a-uuid",
    ] {
        assert_problem(
            &get(&app, path, OBSERVER).await,
            ProblemType::Validation,
            &format!("{path} as the observer"),
        );
    }
    assert_problem(
        &get(
            &app,
            &format!("/admin/agent-conversations/{}", Uuid::new_v4()),
            OBSERVER,
        )
        .await,
        ProblemType::ConversationNotFound,
        "unknown conversation as the observer",
    );
}

// ---------- posts.md section 3: Profile.isObserver ----------

#[tokio::test]
async fn me_names_the_observer_flag_apart_from_the_admin_flag() {
    let app = app();
    for (user, admin, observer) in [
        (OBSERVER, false, true),
        (ADMIN, true, false),
        (BOTH, true, true),
        (LINH, false, false),
    ] {
        let res = get(&app, "/me", user).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.json);
        assert_eq!(res.json["isAdmin"], admin, "{user}");
        assert_eq!(res.json["isObserver"], observer, "{user}");
    }
}

#[tokio::test]
async fn me_ignores_an_observer_flag_sent_by_the_caller() {
    let app = app();
    let res = send(
        &app,
        Method::PATCH,
        "/me",
        LINH,
        Some(json!({ "isObserver": true, "isAdmin": true })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["isObserver"], false);
    assert_problem(
        &get(&app, "/admin/agent-conversations", LINH).await,
        ProblemType::NotAdmin,
        "after PATCH /me",
    );
}
