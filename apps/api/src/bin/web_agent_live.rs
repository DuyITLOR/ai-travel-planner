//! Drives the web agent (`POST /agent/suggest`, `POST /agent/schedule`, `GET
//! /agent/conversations/{id}`) with the real model, locally, over HTTP, with no database and no
//! deployment: the same router `main` serves, with the in-memory stores the contract tests inject
//! through `AppState`, the place data of `data/` and a token signed with a secret made up for the run.
//!
//! ```text
//! rm -f runs/web/prompt-log.jsonl   # the prompt log is appended to
//! LLM_GATEWAY_MODEL=gemini-3.5-flash-lite AGENT_PROMPT_LOG=runs/web/prompt-log.jsonl \
//!   cargo run --manifest-path apps/api/Cargo.toml --release --locked --bin web_agent_live -- \
//!   --data data --out runs/web
//! ```
//!
//! One plan, as a user makes it in the web: a suggest turn, then confirmation 1 (keep six
//! candidates, pin one, drop the rest), then the schedule turn. Writes `summary.json` (tokens, tool
//! calls, seconds, `limitReached`, whether the pin is in the schedule and the dropped places are not)
//! and `conversation.json` (the conversation as `GET /agent/conversations/{id}` answers it) to
//! `--out`. Model: `LLM_GATEWAY_*` as for the api (`apps/api/.env` is loaded when present).
//!
//! With `HERMES_PHOENIX_ENDPOINT` set, both turns are also sent to Phoenix, as the api does.
//!
//! `--group` makes it a group plan instead (`runs/web/group/`): a trip of 3 members in the in-memory
//! trip store, each with a cap and the interests of their travel profile, the turns sent with its
//! `tripId`, and the frozen forecast of `data/weather.json` behind `get_weather` and the rain rule,
//! read on December 15, 2026 so the trip day is inside the 7 days of the rule:
//!
//! ```text
//! rm -f runs/web/group/prompt-log.jsonl
//! LLM_GATEWAY_MODEL=gemini-3.5-flash-lite AGENT_PROMPT_LOG=runs/web/group/prompt-log.jsonl \
//!   cargo run --manifest-path apps/api/Cargo.toml --release --locked --bin web_agent_live -- \
//!   --data data --out runs/web/group --group
//! ```
//!
//! Never run by `pnpm test`: it is a binary, and the tests call no model.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use atp_api::{
    AppState,
    agent::{
        conversations::{InMemoryConversationStore, Mode},
        llm::{ChatModel, GatewayModel, Message, ModelFuture, ToolChoice},
        model::{MenuItem, Place, TravelTime},
        store::InMemoryPlaceStore,
    },
    auth::{AUDIENCE, JwtVerifier},
    build_app,
    config::{
        Config, LlmGatewayConfig, agent_context_tokens_from_env, agent_planner_from_env,
        agent_prompt_log_from_env, phoenix_from_env,
    },
    db::Db,
    travel_profile::store::InMemoryTravelProfileStore,
    travel_profile::{model::TravelProfileInput, store::TravelProfileStore},
    trips::{
        model::NewTrip,
        store::{InMemoryTripStore, TripStore},
    },
    weather::{saigon_today, source::FixedWeatherSource},
};
use jsonwebtoken::{EncodingKey, Header, encode};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

/// What the user types: a day, hours, people, a budget and interests; no name, no email.
const ASK: &str = "Thứ bảy 19/12/2026 đi 3 người, từ 9h tới 18h, mỗi người tối đa 400k, \
thích bảo tàng, cà phê và ăn vặt";
/// The group plan: the members' size, total and caps come from the trip, not from this text.
const ASK_GROUP: &str = "Thứ bảy 19/12/2026 nhóm mình 3 người đi chơi từ 9h tới 18h, mỗi người tối đa 400k, \
thích bảo tàng, cà phê và ăn vặt";
/// The trip of the group plan: its total, and each member's cap and travel-profile interests, the
/// caller first. No name of a member reaches the model (contract 4.9).
const GROUP_BUDGET_VND: i64 = 850_000;
const MEMBERS: [(i64, &[&str]); 3] = [
    (350_000, &["history", "cafe"]),
    (300_000, &["street_food", "cafe"]),
    (400_000, &["history", "local_life"]),
];
/// "Now" for the frozen forecast: 09:00 on December 15, 2026 in Ho Chi Minh City.
const FORECAST_NOW: &str = "2026-12-15T02:00:00Z";
/// Confirmation 1: how many candidates the user keeps, and which of them (0-based) is pinned.
const KEEP: usize = 6;
const PIN_AT: usize = 4;
/// The longest a turn may take (contract section 4.1: 120 s), and a little more.
const TURN_WAIT: Duration = Duration::from_secs(130);

/// The model the api runs with, counting the tokens the gateway reports.
struct Counting {
    inner: GatewayModel,
    calls: AtomicU64,
    without_usage: AtomicU64,
    prompt: AtomicU64,
    completion: AtomicU64,
}

impl ChatModel for Counting {
    fn complete<'a>(
        &'a self,
        messages: &'a [Message],
        tools: &'a [Value],
        choice: ToolChoice,
        timeout: Duration,
    ) -> ModelFuture<'a> {
        Box::pin(async move {
            let reply = self.inner.complete(messages, tools, choice, timeout).await;
            self.calls.fetch_add(1, Ordering::Relaxed);
            match reply.as_ref().ok().and_then(|r| r.usage.as_ref()) {
                Some(u) => {
                    self.prompt.fetch_add(u.prompt_tokens, Ordering::Relaxed);
                    self.completion
                        .fetch_add(u.completion_tokens, Ordering::Relaxed);
                }
                None => {
                    self.without_usage.fetch_add(1, Ordering::Relaxed);
                }
            }
            reply
        })
    }
}

#[derive(Deserialize)]
struct Matrix {
    place_ids: Vec<String>,
    minutes: Vec<Vec<i64>>,
}

fn read<T: serde::de::DeserializeOwned>(dir: &std::path::Path, name: &str) -> anyhow::Result<T> {
    let path = dir.join(name);
    let text = std::fs::read_to_string(&path).with_context(|| path.display().to_string())?;
    serde_json::from_str(&text).with_context(|| path.display().to_string())
}

fn places(dir: &std::path::Path) -> anyhow::Result<InMemoryPlaceStore> {
    let places: Vec<Place> = read(dir, "places.json")?;
    let menu: Vec<MenuItem> = read(dir, "menu_items.json")?;
    let matrix: Matrix = read(dir, "travel_time_matrix.json")?;
    let mut travel = Vec::new();
    for (i, from) in matrix.place_ids.iter().enumerate() {
        for (j, to) in matrix.place_ids.iter().enumerate() {
            travel.push(TravelTime {
                from_place_id: from.clone(),
                to_place_id: to.clone(),
                minutes: matrix.minutes[i][j],
            });
        }
    }
    Ok(InMemoryPlaceStore {
        places,
        menu,
        travel,
        unavailable: false,
    })
}

/// `data/weather.json` as Open-Meteo answers (the shape `weather::parse_forecast` reads): the
/// hourly rain of each frozen day. The file has no sky, temperature or rain amount, so the weather
/// code is one the api does not know (its summary is "Không rõ") and the measures are `null`. The
/// api keeps 14 days from today: the days after the file's last one are filled with the same
/// unknown code and no hourly series; they are 8 days ahead or more, where the rain rule never runs.
fn frozen_forecast(dir: &std::path::Path, today: chrono::NaiveDate) -> anyhow::Result<Vec<u8>> {
    let file: Value = read(dir, "weather.json")?;
    let frozen = file["days"]
        .as_object()
        .context("weather.json: no `days`")?;
    let (mut time, mut max, mut hours, mut rain) = (vec![], vec![], vec![], vec![]);
    for day in today.iter_days().take(16) {
        let key = day.format("%Y-%m-%d").to_string();
        match frozen.get(&key).and_then(|d| d["rain"].as_array()) {
            Some(by_hour) => {
                max.push(
                    by_hour
                        .iter()
                        .filter_map(Value::as_u64)
                        .max()
                        .map_or(Value::Null, Value::from),
                );
                for (h, p) in by_hour.iter().enumerate() {
                    hours.push(format!("{key}T{h:02}:00"));
                    rain.push(p.clone());
                }
            }
            None => max.push(Value::Null),
        }
        time.push(key);
    }
    let n = time.len();
    Ok(json!({
        "daily": {
            "time": time,
            "weather_code": vec![-1; n],
            "precipitation_probability_max": max,
            "precipitation_sum": vec![Value::Null; n],
            "temperature_2m_max": vec![Value::Null; n],
            "temperature_2m_min": vec![Value::Null; n],
        },
        "hourly": { "time": hours, "precipitation_probability": rain },
    })
    .to_string()
    .into_bytes())
}

struct Client {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl Client {
    async fn send(&self, req: reqwest::RequestBuilder) -> anyhow::Result<(u16, Value)> {
        let res = req.bearer_auth(&self.token).send().await?;
        let status = res.status().as_u16();
        let bytes = res.bytes().await?;
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Ok((status, body))
    }

    async fn post(&self, path: &str, body: &Value) -> anyhow::Result<Value> {
        let req = self
            .http
            .post(format!("{}{path}", self.base))
            .header("content-type", "application/json")
            .body(serde_json::to_vec(body)?);
        let (status, body) = self.send(req).await?;
        if status != 202 {
            bail!("POST {path}: {status} {body}");
        }
        Ok(body)
    }

    async fn conversation(&self, id: &str) -> anyhow::Result<Value> {
        let req = self
            .http
            .get(format!("{}/agent/conversations/{id}", self.base));
        let (status, body) = self.send(req).await?;
        if status != 200 {
            bail!("GET conversation: {status} {body}");
        }
        Ok(body)
    }

    /// The agent's message that ends the turn started by `after` (contract 4.1: `id > messageId`).
    async fn reply(&self, conversation: &str, after: i64) -> anyhow::Result<Value> {
        let until = Instant::now() + TURN_WAIT;
        while Instant::now() < until {
            let conv = self.conversation(conversation).await?;
            let found = conv["messages"].as_array().and_then(|ms| {
                ms.iter()
                    .find(|m| m["role"] == "assistant" && m["id"].as_i64() > Some(after))
                    .cloned()
            });
            if let Some(m) = found {
                return Ok(m);
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        bail!("no answer within {} s", TURN_WAIT.as_secs())
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if dotenvy::dotenv().is_err() {
        dotenvy::from_path("apps/api/.env").ok();
    }
    let mut data = PathBuf::from("data");
    let mut out = PathBuf::from("runs/web");
    let mut group = false;
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--data" => data = it.next().context("--data needs a value")?.into(),
            "--out" => out = it.next().context("--out needs a value")?.into(),
            "--group" => group = true,
            other => {
                bail!(
                    "unknown option {other}\nusage: web_agent_live [--data DIR] [--out DIR] [--group]"
                )
            }
        }
    }
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "atp_api=warn".into()))
        .with_writer(std::io::stderr)
        .init();
    // The prompt log is appended to a file in `--out`: the folder must exist before the first turn.
    std::fs::create_dir_all(&out)?;
    let gateway = LlmGatewayConfig::from_env()
        .context("LLM_GATEWAY_BASE_URL, LLM_GATEWAY_API_KEY and LLM_GATEWAY_MODEL must be set")?;
    let model_name = gateway.model.clone();
    let model = Arc::new(Counting {
        inner: GatewayModel::from_config(&gateway)?,
        calls: AtomicU64::new(0),
        without_usage: AtomicU64::new(0),
        prompt: AtomicU64::new(0),
        completion: AtomicU64::new(0),
    });

    // A secret made up for this run only: the token is good for this process and nothing else.
    let secret = format!("{}{}", Uuid::new_v4(), Uuid::new_v4());
    let user = Uuid::new_v4();
    let profiles = Arc::new(InMemoryTravelProfileStore::default());
    profiles.insert_account(user);
    let mut state = AppState::new(Db::disabled())
        .with_places(Arc::new(places(&data)?))
        .with_auth(JwtVerifier::new(Some(&secret)))
        .with_conversations(Arc::new(InMemoryConversationStore::new(Mode::Working)))
        .with_travel_profiles(profiles.clone())
        .with_model(model.clone())
        .with_agent_planner(agent_planner_from_env())
        .with_agent_context_tokens(agent_context_tokens_from_env());
    if let Some(path) = agent_prompt_log_from_env() {
        state = state.with_prompt_log(path);
    }
    let phoenix = phoenix_from_env();
    if let Some(config) = phoenix.clone() {
        state = state
            .with_model_name(model_name.clone())
            .with_phoenix(config);
    }
    // The group plan: a trip of `MEMBERS`, the caller its owner, and the frozen forecast.
    let mut trip_id: Option<Uuid> = None;
    if group {
        let trips = Arc::new(InMemoryTripStore::default());
        let users: Vec<Uuid> = std::iter::once(user)
            .chain((1..MEMBERS.len()).map(|_| Uuid::new_v4()))
            .collect();
        for (i, (u, (_, interests))) in users.iter().zip(MEMBERS).enumerate() {
            trips.insert_account(*u, &format!("Thành viên {}", i + 1));
            profiles.insert_account(*u);
            profiles
                .put(
                    *u,
                    TravelProfileInput {
                        interests: interests.to_vec(),
                        pace: None,
                        daily_budget: None,
                        free_times: vec![],
                    },
                )
                .await
                .map_err(|e| anyhow::anyhow!("travel profile: {e:?}"))?;
        }
        let trip = trips
            .create(
                user,
                NewTrip {
                    name: "Nhóm cuối tuần".into(),
                    budget_vnd: GROUP_BUDGET_VND,
                },
            )
            .await
            .map_err(|e| anyhow::anyhow!("trip: {e:?}"))?;
        let invite = trips
            .new_invite(user, trip.id)
            .await
            .map_err(|e| anyhow::anyhow!("invite: {e:?}"))?
            .invite
            .context("no invite")?;
        for u in &users[1..] {
            trips
                .join(*u, invite.token.clone())
                .await
                .map_err(|e| anyhow::anyhow!("join: {e:?}"))?;
        }
        for (u, (cap, _)) in users.iter().zip(MEMBERS) {
            trips
                .set_cap(*u, trip.id, *u, Some(cap))
                .await
                .map_err(|e| anyhow::anyhow!("cap: {e:?}"))?;
        }
        let now: chrono::DateTime<chrono::Utc> = FORECAST_NOW.parse()?;
        let today = saigon_today(now);
        let source = FixedWeatherSource::new(Ok(frozen_forecast(&data, today)?))
            // weather.json: "no Vietnamese public holiday falls on these dates".
            .with_holidays(2026, Ok(b"[]".to_vec()))
            .with_holidays(2027, Ok(b"[]".to_vec()));
        state = state
            .with_trips(trips)
            .with_weather(Arc::new(source), Arc::new(move || now));
        trip_id = Some(trip.id);
    }
    let config = Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    };
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let addr = listener.local_addr()?;
    let app = build_app(&config, state);
    tokio::spawn(async move { axum::serve(listener, app).await });

    let exp = chrono::Utc::now().timestamp() + 3600;
    let token = encode(
        &Header::default(),
        &json!({ "sub": user, "aud": AUDIENCE, "exp": exp, "role": "authenticated" }),
        &EncodingKey::from_secret(secret.as_bytes())?,
    )?;
    let client = Client {
        http: reqwest::Client::builder().build()?,
        base: format!("http://{addr}"),
        token,
    };

    let started_at = chrono::Utc::now();
    let wall = Instant::now();
    let ask = if group { ASK_GROUP } else { ASK };
    let mut body = json!({ "messages": [{ "role": "user", "text": ask }] });
    if let Some(id) = trip_id {
        body["tripId"] = json!(id);
    }
    let sent = client.post("/agent/suggest", &body).await?;
    let conv = sent["conversationId"]
        .as_str()
        .context("no conversationId")?
        .to_string();
    let suggest = client
        .reply(&conv, sent["messageId"].as_i64().unwrap_or(0))
        .await?;
    eprintln!("suggest: {} {}", suggest["kind"], suggest["text"]);
    if suggest["kind"] != "candidates" {
        bail!("the suggest turn did not offer candidates: {suggest}");
    }
    let offered: Vec<String> = suggest["payload"]["candidates"]
        .as_array()
        .map(|cs| {
            cs.iter()
                .filter_map(|c| c["placeId"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if offered.is_empty() {
        bail!("no candidates");
    }
    let kept: Vec<String> = offered.iter().take(KEEP).cloned().collect();
    let pinned = vec![kept[PIN_AT.min(kept.len() - 1)].clone()];
    let dropped: Vec<String> = offered.iter().skip(KEEP).cloned().collect();

    let sent = client
        .post(
            "/agent/schedule",
            &json!({
                "request": suggest["payload"]["request"],
                "placeIds": kept,
                "pinnedIds": pinned,
                "droppedIds": dropped,
                "conversationId": conv,
            }),
        )
        .await?;
    let schedule = client
        .reply(&conv, sent["messageId"].as_i64().unwrap_or(0))
        .await?;
    let wall_seconds = wall.elapsed().as_secs_f64();
    eprintln!("schedule: {} {}", schedule["kind"], schedule["text"]);

    let reply = &schedule["payload"];
    let in_schedule: Vec<String> = reply["stops"]
        .as_array()
        .map(|s| {
            s.iter()
                .filter_map(|x| x["placeId"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let n = |v: &Value| v.as_f64().unwrap_or(0.0);
    let turn = |m: &Value| {
        json!({
            "kind": m["kind"],
            "toolCalls": m["payload"]["toolCalls"],
            "seconds": m["payload"]["seconds"],
            "limitReached": m["payload"]["limitReached"],
        })
    };
    let summary = json!({
        "startedAt": started_at.to_rfc3339(),
        "model": model_name,
        "planner": agent_planner_from_env(),
        "ask": ask,
        "group": trip_id.map(|_| json!({
            "members": MEMBERS.len(),
            "budgetVnd": GROUP_BUDGET_VND,
            "capsVnd": MEMBERS.iter().map(|m| m.0).collect::<Vec<_>>(),
            "interests": MEMBERS.iter().map(|m| m.1).collect::<Vec<_>>(),
            "forecast": "data/weather.json, read at 2026-12-15 09:00 (UTC+7)",
        })),
        "request": suggest["payload"]["request"],
        "suggest": turn(&suggest),
        "offered": offered,
        "selection": { "placeIds": kept, "pinnedIds": pinned, "droppedIds": dropped },
        "schedule": turn(&schedule),
        "plan": {
            "toolCalls": suggest["payload"]["toolCalls"].as_u64().unwrap_or(0) + reply["toolCalls"].as_u64().unwrap_or(0),
            "seconds": ((n(&suggest["payload"]["seconds"]) + n(&reply["seconds"])) * 1000.0).round() / 1000.0,
            "limitReached": suggest["payload"]["limitReached"] == true || reply["limitReached"] == true,
        },
        "stops": in_schedule,
        "complete": reply["complete"],
        "violations": reply["violations"],
        "ruleWarnings": reply["ruleWarnings"].as_array().map_or(0, Vec::len),
        "ruleWarningCodes": reply["ruleWarnings"].as_array().map(|w| w.iter().map(|x| x["rule"].clone()).collect::<Vec<_>>()),
        "everyStopHasAnItem": reply["stops"].as_array().is_some_and(|s| s.iter().all(|x| x["items"].as_array().is_some_and(|i| !i.is_empty()))),
        "cost": reply["cost"],
        "pinnedInSchedule": pinned.iter().all(|p| in_schedule.contains(p)),
        "droppedNotInSchedule": dropped.iter().all(|d| !in_schedule.contains(d)),
        "everyStopWasKept": in_schedule.iter().all(|s| kept.contains(s)),
        "modelCalls": model.calls.load(Ordering::Relaxed),
        "callsWithoutUsage": model.without_usage.load(Ordering::Relaxed),
        "promptTokens": model.prompt.load(Ordering::Relaxed),
        "completionTokens": model.completion.load(Ordering::Relaxed),
        "wallSeconds": (wall_seconds * 1000.0).round() / 1000.0,
    });
    std::fs::write(
        out.join("summary.json"),
        serde_json::to_string_pretty(&summary)? + "\n",
    )?;
    std::fs::write(
        out.join("conversation.json"),
        serde_json::to_string_pretty(&client.conversation(&conv).await?)? + "\n",
    )?;
    println!("{}", serde_json::to_string_pretty(&summary)?);
    if phoenix.is_some() {
        // The last turn is exported after its message is saved: do not exit before that.
        tokio::time::sleep(Duration::from_secs(6)).await;
    }
    Ok(())
}
