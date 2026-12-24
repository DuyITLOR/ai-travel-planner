//! Contract tests for the agent dashboard and the SLO's alert history, docs/contract/admin.md
//! sections 2, 3, 5.15 and 5.16 (with docs/contract/agent.md 4.11). Section numbers in the test
//! names point at admin.md. Profiles and the admin flag live in `InMemoryPostStore`, runs and
//! alerts in `InMemoryTraceStore`, the clock is fixed; tokens are checked against a fixed
//! secret. No network, no database, no LLM.

use std::sync::{Arc, OnceLock};

use atp_api::{
    AppState,
    admin::store::InMemoryAdminStore,
    agent::{
        trace::{RunRecord, Step, TracedRun, Turn},
        trace_store::{InMemoryTraceStore, NewAlert, TraceStore},
    },
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    companions::store::InMemoryCompanionStore,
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
use chrono::{DateTime, TimeZone, Utc};
use http_body_util::BodyExt;
use jsonwebtoken::{EncodingKey, Header, encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

// ---------- fixture ----------

const SECRET: &str = "admin-observability-test-secret-not-a-real-one";

const ADMIN: Uuid = Uuid::from_u128(0xad00_0000_0000_4000_8000_0000_0000_0001);
const LINH: Uuid = Uuid::from_u128(0x6f1c_2f9e_4f7b_4c8e_9a51_0f8a_2a3b_1c22);
const A: Uuid = Uuid::from_u128(0xa000_0000_0000_4000_8000_0000_0000_000a);
const B: Uuid = Uuid::from_u128(0xb000_0000_0000_4000_8000_0000_0000_000b);
const LEGACY: Uuid = Uuid::from_u128(0xc000_0000_0000_4000_8000_0000_0000_000c);

fn config() -> Config {
    Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    }
}

fn at(day: u32, h: u32, m: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, day, h, m, 0)
        .single()
        .unwrap()
}

/// The dashboard's `to`.
fn now() -> DateTime<Utc> {
    at(23, 12, 0)
}

fn step(kind: &str, name: &str, ok: bool, detail: Value) -> Step {
    Step {
        seq: 0,
        kind: kind.into(),
        name: name.into(),
        start_ms: 0,
        duration_ms: 1,
        ok,
        detail,
    }
}

struct Seed {
    conversation: Uuid,
    plan: Option<u32>,
    turn: Turn,
    started: DateTime<Utc>,
    elapsed_ms: u64,
    outcome: &'static str,
    limit: Option<&'static str>,
}

fn seeded(s: Seed) -> TracedRun {
    TracedRun {
        record: RunRecord {
            run_id: Uuid::new_v4(),
            conversation_id: s.conversation,
            user_id: LINH,
            turn: s.turn,
            message_id: None,
            started_at: s.started,
            elapsed_ms: s.elapsed_ms,
            outcome: s.outcome.into(),
            model: Some("gemini-3.5-flash-lite".into()),
            tool_calls: 0,
            model_calls: 1,
            repair_rounds: 0,
            prompt_tokens: 1000,
            completion_tokens: 100,
            steps: Vec::new(),
        },
        plan_seq: s.plan,
        limit_hit: s.limit.map(str::to_string),
        logs: Vec::new(),
    }
}

/// Six runs on 23 Dec between 09:10 and 11:30, and one on 21 Dec, outside a 24-hour window but
/// inside the month.
fn traces() -> InMemoryTraceStore {
    let mut repaired = seeded(Seed {
        conversation: A,
        plan: Some(0),
        turn: Turn::Schedule,
        started: at(23, 9, 20),
        elapsed_ms: 20_000,
        outcome: "draft",
        limit: Some("repairs"),
    });
    repaired.record.repair_rounds = 1;
    repaired.record.steps = vec![
        step("tool", "get_menu", true, json!({ "seeded": true })),
        step("tool", "get_menu", false, json!({ "error": "placeId" })),
        step(
            "validator",
            "validate",
            false,
            json!({ "violations": ["overlap"] }),
        ),
        step(
            "repair",
            "repair round 1",
            true,
            json!({ "rules": ["overlap"] }),
        ),
    ];
    let mut old = seeded(Seed {
        conversation: LEGACY,
        plan: Some(0),
        turn: Turn::Suggest,
        started: at(21, 8, 0),
        elapsed_ms: 1_000,
        outcome: "question",
        limit: None,
    });
    old.record.prompt_tokens = 1_000_000;
    old.record.completion_tokens = 0;
    InMemoryTraceStore::default()
        .with_traced_run(seeded(Seed {
            conversation: A,
            plan: Some(0),
            turn: Turn::Suggest,
            started: at(23, 9, 10),
            elapsed_ms: 10_000,
            outcome: "candidates",
            limit: Some("tool-calls"),
        }))
        .with_traced_run(repaired)
        .with_traced_run(seeded(Seed {
            conversation: B,
            plan: Some(0),
            turn: Turn::Suggest,
            started: at(23, 10, 5),
            elapsed_ms: 4_000,
            outcome: "candidates",
            limit: None,
        }))
        .with_traced_run(seeded(Seed {
            conversation: B,
            plan: Some(0),
            turn: Turn::Schedule,
            started: at(23, 10, 30),
            elapsed_ms: 70_000,
            outcome: "draft",
            limit: Some("deadline"),
        }))
        // A plan with no schedule turn is not counted as a plan.
        .with_traced_run(seeded(Seed {
            conversation: B,
            plan: Some(1),
            turn: Turn::Suggest,
            started: at(23, 11, 0),
            elapsed_ms: 2_000,
            outcome: "agent-failed",
            limit: None,
        }))
        // Recorded before `planSeq`: a turn, never part of a plan.
        .with_run(
            seeded(Seed {
                conversation: LEGACY,
                plan: None,
                turn: Turn::Schedule,
                started: at(23, 11, 30),
                elapsed_ms: 120_000,
                outcome: "timeout",
                limit: None,
            })
            .record,
        )
        .with_traced_run(old)
}

fn app_with(traces: InMemoryTraceStore) -> Router {
    let posts = InMemoryPostStore::default();
    posts.insert_profile(ADMIN, "Quản trị", false);
    posts.set_admin(ADMIN, true);
    posts.insert_profile(LINH, "Linh", false);
    let posts = Arc::new(posts);
    let companions = Arc::new(InMemoryCompanionStore::default());
    let admin = Arc::new(InMemoryAdminStore::new(posts.clone(), companions.clone()));
    let state = AppState::new(Db::disabled())
        .with_posts(posts)
        .with_companions(companions)
        .with_admin(admin)
        .with_traces(Arc::new(traces))
        .with_clock(Arc::new(now))
        .with_auth(JwtVerifier::new(Some(SECRET)));
    build_app(&config(), state)
}

fn app() -> Router {
    app_with(traces())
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

async fn send(app: &Router, method: Method, path: &str, user: Option<Uuid>) -> Res {
    let mut b = Request::builder().method(method).uri(path);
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

async fn get(app: &Router, path: &str, user: Uuid) -> Res {
    send(app, Method::GET, path, Some(user)).await
}

async fn ok(app: &Router, path: &str) -> Value {
    let res = get(app, path, ADMIN).await;
    assert_eq!(res.status, StatusCode::OK, "{path}: {}", res.json);
    assert_eq!(res.headers["content-type"], "application/json");
    res.json
}

// ---------- the contract ----------

#[derive(Debug, Clone)]
struct Row {
    slug: String,
    status: u16,
    title: String,
    extra: Option<String>,
}

fn contract() -> &'static str {
    static DOC: OnceLock<String> = OnceLock::new();
    DOC.get_or_init(|| {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/contract/admin.md");
        std::fs::read_to_string(path).expect("docs/contract/admin.md exists")
    })
}

fn contract_table() -> &'static Vec<Row> {
    static TABLE: OnceLock<Vec<Row>> = OnceLock::new();
    TABLE.get_or_init(|| {
        contract()
            .lines()
            .filter_map(|line| {
                let cells: Vec<&str> = line.split('|').map(str::trim).collect();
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

/// The first ```json block after `heading` in admin.md.
fn example_after(heading: &str) -> Value {
    let doc = contract();
    let from = doc
        .find(heading)
        .unwrap_or_else(|| panic!("admin.md has {heading}"));
    let rest = &doc[from..];
    let start = rest.find("```json\n").expect("an example") + "```json\n".len();
    let end = rest[start..].find("\n```").expect("the example ends");
    serde_json::from_str(&rest[start..start + end]).expect("the example is JSON")
}

fn keys(v: &Value) -> Vec<String> {
    let mut k: Vec<String> = v.as_object().expect("an object").keys().cloned().collect();
    k.sort_unstable();
    k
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

// ---------- sections 2 and 3 ----------

#[tokio::test]
async fn s2_401_without_a_token() {
    let app = app();
    for path in ["/admin/agent-metrics", "/admin/alerts"] {
        let res = send(&app, Method::GET, path, None).await;
        assert_problem(&res, ProblemType::Unauthenticated);
        assert_eq!(res.headers["www-authenticate"], "Bearer");
    }
}

#[tokio::test]
async fn s2_403_not_admin_before_a_bad_query() {
    let app = app();
    for path in [
        "/admin/agent-metrics?hours=abc",
        "/admin/agent-metrics?hours=0",
        "/admin/agent-metrics",
        "/admin/alerts",
    ] {
        let res = get(&app, path, LINH).await;
        assert_problem(&res, ProblemType::NotAdmin);
    }
}

#[tokio::test]
async fn s3_405_with_allow_header() {
    let app = app();
    for path in ["/admin/agent-metrics", "/admin/alerts"] {
        for method in [Method::POST, Method::PUT, Method::DELETE, Method::PATCH] {
            let res = send(&app, method.clone(), path, Some(ADMIN)).await;
            assert_problem(&res, ProblemType::MethodNotAllowed);
            assert_eq!(res.headers["allow"], "GET, HEAD", "{method} {path}");
        }
        let line = contract()
            .lines()
            .find(|l| l.contains(&format!("`{path}`")))
            .unwrap_or_else(|| panic!("section 3 lists {path}"));
        assert!(line.contains("`GET, HEAD`"), "{line}");
    }
}

// ---------- 5.15 ----------

#[tokio::test]
async fn s5_15_hours_bounds() {
    let app = app();
    for bad in ["0", "169", "abc", "1.5", "-1", ""] {
        let res = get(&app, &format!("/admin/agent-metrics?hours={bad}"), ADMIN).await;
        assert_problem(&res, ProblemType::Validation);
        assert_eq!(pointers(&res), ["?hours"], "hours={bad}");
    }
    for (query, hours) in [("", 24), ("?hours=1", 1), ("?hours=168", 168)] {
        let body = ok(&app, &format!("/admin/agent-metrics{query}")).await;
        assert_eq!(body["hours"], hours, "{query}");
    }
}

#[tokio::test]
async fn s5_15_has_the_shape_of_the_contract_example() {
    let app = app();
    let body = ok(&app, "/admin/agent-metrics").await;
    let example = example_after("### 5.15");
    assert_eq!(keys(&body), keys(&example));
    for member in [
        "planSeconds",
        "turnSeconds",
        "toolCalls",
        "repairRounds",
        "violationsBlocked",
        "limitStops",
        "tokens",
        "spend",
        "slo",
    ] {
        assert_eq!(keys(&body[member]), keys(&example[member]), "{member}");
    }
    assert_eq!(
        keys(&body["plansPerHour"][0]),
        keys(&example["plansPerHour"][0])
    );
    assert_eq!(keys(&body["outcomes"][0]), keys(&example["outcomes"][0]));
    assert_eq!(
        keys(&body["violationsBlocked"]["byRule"][0]),
        keys(&example["violationsBlocked"]["byRule"][0])
    );
}

#[tokio::test]
async fn s5_15_numbers_from_seeded_runs() {
    let app = app();
    let m = ok(&app, "/admin/agent-metrics").await;
    assert_eq!(m["from"], "2026-12-22T12:00:00.000000Z");
    assert_eq!(m["to"], "2026-12-23T12:00:00.000000Z");
    assert_eq!(m["turns"], 6);
    // Plans with a schedule turn in the window: A's and B's first.
    assert_eq!(m["plans"], 2);
    assert_eq!(
        m["plansPerHour"],
        json!([
            { "hour": "2026-12-23T09:00:00.000000Z", "plans": 1 },
            { "hour": "2026-12-23T10:00:00.000000Z", "plans": 1 }
        ])
    );
    // Agent time of a plan: A's 10 + 20 s, B's 4 + 70 s.
    assert_eq!(m["planSeconds"], json!({ "p50": 30.0, "p90": 74.0 }));
    assert_eq!(m["turnSeconds"], json!({ "p50": 10.0, "p90": 120.0 }));
    assert_eq!(m["toolCalls"], json!({ "total": 2, "wellFormed": 1 }));
    assert_eq!(
        m["repairRounds"],
        json!({ "total": 1, "runsWithRepairs": 1 })
    );
    assert_eq!(
        m["violationsBlocked"],
        json!({ "total": 1, "byRule": [{ "rule": "overlap", "count": 1 }] })
    );
    assert_eq!(
        m["limitStops"],
        json!({ "toolCalls": 1, "deadline": 1, "repairs": 1, "planSpent": 0, "serverSchedule": 0 })
    );
    assert_eq!(
        m["outcomes"],
        json!([
            { "outcome": "candidates", "count": 2 },
            { "outcome": "draft", "count": 2 },
            { "outcome": "agent-failed", "count": 1 },
            { "outcome": "timeout", "count": 1 }
        ])
    );
    assert_eq!(m["tokens"], json!({ "prompt": 6000, "completion": 600 }));
    // 6000 × 0.30 + 600 × 2.50 micro-USD in the window; the month adds 1M tokens × 0.30.
    let spend = &m["spend"];
    assert_eq!(spend["windowMicroUsd"], 3300);
    assert_eq!(spend["monthMicroUsd"], 303_300);
    assert_eq!(spend["capMicroUsd"], 5_000_000);
    for key in ["windowMicroUsd", "monthMicroUsd", "capMicroUsd"] {
        assert!(spend[key].is_u64(), "{key} is an integer: {spend}");
    }
    // Two turns in the SLO's hour: fewer than 5, not judged.
    assert_eq!(
        m["slo"],
        json!({
            "turnSeconds": 60, "targetPercent": 90, "windowMinutes": 60, "minTurns": 5,
            "turnsInWindow": 2, "withinPercent": null, "breached": false
        })
    );
}

#[tokio::test]
async fn s5_15_a_short_window_leaves_older_runs_out() {
    let app = app();
    let m = ok(&app, "/admin/agent-metrics?hours=1").await;
    assert_eq!(m["turns"], 2);
    assert_eq!(m["plans"], 0);
    assert_eq!(m["plansPerHour"], json!([]));
    assert_eq!(m["planSeconds"], json!({ "p50": null, "p90": null }));
}

#[tokio::test]
async fn s5_15_the_slo_is_breached_under_its_target() {
    let mut store = InMemoryTraceStore::default();
    for (minute, ms) in [
        (10, 1_000),
        (20, 1_000),
        (30, 1_000),
        (40, 61_000),
        (50, 90_000),
    ] {
        store = store.with_traced_run(seeded(Seed {
            conversation: A,
            plan: Some(0),
            turn: Turn::Suggest,
            started: at(23, 11, minute),
            elapsed_ms: ms,
            outcome: "question",
            limit: None,
        }));
    }
    let app = app_with(store);
    let m = ok(&app, "/admin/agent-metrics").await;
    assert_eq!(m["slo"]["turnsInWindow"], 5);
    assert_eq!(m["slo"]["withinPercent"], 60.0);
    assert_eq!(m["slo"]["breached"], true);
}

// ---------- 5.16 ----------

fn alert(fired: DateTime<Utc>, run: Uuid) -> NewAlert {
    NewAlert {
        rule: "turn-latency".into(),
        fired_at: fired,
        value_percent: 60.0,
        target_percent: 90,
        turn_seconds: 60,
        window_minutes: 60,
        turns_in_window: 5,
        run_id: run,
    }
}

#[tokio::test]
async fn s5_16_lists_alerts_newest_first() {
    let store = InMemoryTraceStore::default();
    let first_run = Uuid::from_u128(1);
    let second_run = Uuid::from_u128(2);
    let first = store
        .fire_alert(alert(at(23, 8, 0), first_run))
        .await
        .unwrap()
        .expect("no alert was open");
    store.mark_notified(first).await.unwrap();
    assert_eq!(
        store.fire_alert(alert(at(23, 8, 30), second_run)).await,
        Ok(None),
        "one open alert per rule"
    );
    assert!(
        store
            .resolve_alert("turn-latency".into(), at(23, 9, 0))
            .await
            .unwrap()
    );
    let second = store
        .fire_alert(alert(at(23, 10, 0), second_run))
        .await
        .unwrap()
        .expect("the first one was resolved");

    let app = app_with(store);
    let body = ok(&app, "/admin/alerts").await;
    assert_eq!(keys(&body), ["alerts"]);
    let alerts = body["alerts"].as_array().unwrap();
    assert_eq!(alerts.len(), 2);
    let example = example_after("### 5.16");
    for a in alerts {
        assert_eq!(keys(a), keys(&example));
    }
    assert_eq!(alerts[0]["id"], second.to_string());
    assert_eq!(alerts[0]["resolvedAt"], Value::Null);
    assert_eq!(alerts[0]["notified"], false);
    assert_eq!(alerts[0]["runId"], second_run.to_string());
    assert_eq!(alerts[1]["id"], first.to_string());
    assert_eq!(alerts[1]["firedAt"], "2026-12-23T08:00:00.000000Z");
    assert_eq!(alerts[1]["resolvedAt"], "2026-12-23T09:00:00.000000Z");
    assert_eq!(alerts[1]["notified"], true);
    assert_eq!(alerts[1]["rule"], "turn-latency");
    assert_eq!(alerts[1]["valuePercent"], 60.0);
    assert_eq!(alerts[1]["turnsInWindow"], 5);
}

#[tokio::test]
async fn s5_16_no_alert_is_an_empty_list() {
    let app = app_with(InMemoryTraceStore::default());
    assert_eq!(ok(&app, "/admin/alerts").await, json!({ "alerts": [] }));
}
