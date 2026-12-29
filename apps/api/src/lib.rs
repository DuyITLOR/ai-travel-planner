pub mod admin;
pub mod agent;
pub mod auth;
pub mod companions;
pub mod config;
pub mod db;
pub mod directions;
pub mod itineraries;
pub mod logging;
pub mod logs;
pub mod messages;
pub mod notebook;
pub mod observe;
pub mod plans;
pub mod posts;
pub mod problem;
mod routes;
pub mod sessions;
pub mod travel_profile;
pub mod trip_eval;
pub mod trips;
pub mod weather;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    http::{HeaderName, HeaderValue, StatusCode, header},
};
use serde_json::json;
use tower_http::{
    cors::{Any, CorsLayer},
    trace::TraceLayer,
};

use crate::{
    admin::{pg::PgAdminStore, store::AdminStore},
    agent::{
        conversations::ConversationStore,
        conversations_pg::PgConversationStore,
        llm::ChatModel,
        prompt_log::PromptLog,
        store::{PgPlaceStore, PlaceStore},
        trace_pg::PgTraceStore,
        trace_store::TraceStore,
        turns::RunningTurns,
    },
    auth::JwtVerifier,
    companions::{cache::ScoreCache, pg::PgCompanionStore, store::CompanionStore},
    config::Config,
    db::Db,
    directions::{
        CachedDirections,
        source::{DEFAULT_OSRM_URL, OsrmSource, RouteSource},
        store::{PgPlaceCoords, PlaceCoords},
    },
    itineraries::{pg::PgItineraryStore, store::ItineraryStore},
    logging::RunLogs,
    logs::{pg::PgLogStore, store::LogStore},
    messages::{pg::PgMessageStore, store::MessageStore},
    notebook::{pg::PgNotebookStore, store::NotebookStore},
    observe::{
        Notifier, Pricing, Slo,
        phoenix::{Phoenix, PhoenixConfig},
    },
    plans::store::{InMemoryPlanStore, PlanStore},
    posts::{pg::PgPostStore, store::PostStore},
    sessions::{pg::PgSessionStore, store::SessionStore},
    travel_profile::{pg::PgTravelProfileStore, store::TravelProfileStore},
    trips::{pg::PgTripStore, store::TripStore},
    weather::{
        CachedWeather, Clock,
        source::{OpenMeteoSource, WeatherSource},
        system_clock,
    },
};

/// State dùng chung cho mọi handler.
#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub started_at: Arc<Instant>,
    pub plans: Arc<dyn PlanStore>,
    pub posts: Arc<dyn PostStore>,
    pub travel_profiles: Arc<dyn TravelProfileStore>,
    /// Groups: docs/contract/trips.md.
    pub trips: Arc<dyn TripStore>,
    /// Saved itineraries (docs/contract/itineraries.md).
    pub itineraries: Arc<dyn ItineraryStore>,
    /// The place notebook (docs/contract/notebook.md).
    pub notebook: Arc<dyn NotebookStore>,
    /// Planning sessions (docs/contract/itineraries.md 4.8, admin.md 5.17).
    pub sessions: Arc<dyn SessionStore>,
    /// Public profiles, blocks and reports (docs/contract/companions.md).
    pub companions: Arc<dyn CompanionStore>,
    /// The model's companion scores per caller, reused for 10 minutes (companions.md section 5).
    pub companion_scores: Arc<ScoreCache>,
    /// Direct messages and trip invites (docs/contract/messages.md).
    pub messages: Arc<dyn MessageStore>,
    /// Admin review and business applications (docs/contract/admin.md).
    pub admin: Arc<dyn AdminStore>,
    pub auth: JwtVerifier,
    /// Place data the agent reads (docs/contract/agent.md).
    pub places: Arc<dyn PlaceStore>,
    /// The agent's chat history (docs/contract/agent.md sections 4.6, 4.7).
    pub conversations: Arc<dyn ConversationStore>,
    /// The traces of agent turns (docs/contract/agent.md 4.10), read by admins (admin.md 5.13).
    pub traces: Arc<dyn TraceStore>,
    /// The agent's model; `None` until `LLM_GATEWAY_*` is configured (`503 agent-unavailable`).
    pub model: Option<Arc<dyn ChatModel>>,
    /// `LLM_GATEWAY_MODEL`, the `model` each trace records (agent.md 4.10); `None` here.
    pub model_name: Option<String>,
    /// Time one agent request may take: 90 s (contract section 4.4). Tests shorten it.
    pub agent_deadline: Duration,
    /// Time one background turn of `/agent/suggest` may take in all: 120 s (contract
    /// section 4.1). Tests shorten it.
    pub agent_turn_timeout: Duration,
    /// The conversations with a turn running (contract section 2 step 6a): one at a time.
    pub agent_turns: Arc<RunningTurns>,
    /// Whether `/agent/suggest` plans before its tool loop (`agent::planner`). Off here, so a
    /// scripted test model sees the loop's calls only; `main` turns it on from `AGENT_PLANNER`.
    pub agent_planner: bool,
    /// Whether the agent and the itinerary rules read the forecast (`get_weather`,
    /// `rain-outdoor`). Off here, so a test that injects no weather source reaches no network;
    /// `main` and `with_weather` turn it on.
    pub forecast_rules: bool,
    /// The model's context window in tokens, the `limit` of `/agent/suggest`'s `context`
    /// (contract section 4.1); `main` reads it from `LLM_GATEWAY_CONTEXT_TOKENS`.
    pub agent_context_tokens: u64,
    /// Where each model request is appended as one JSON line (contract section 4.9). `None`
    /// here and everywhere `AGENT_PROMPT_LOG` is unset: nothing is written.
    pub prompt_log: Option<Arc<PromptLog>>,
    /// The forecast and holidays behind `GET /weather` (docs/contract/weather.md), cached.
    pub weather: Arc<CachedWeather>,
    /// Road routes between itinerary stops (docs/contract/directions.md), cached.
    pub directions: Arc<CachedDirections>,
    /// The log lines of each running turn (agent.md 4.10 `logs`), filled by the `RunLogLayer`
    /// that `main` builds on the same handle; empty here, where no layer fills it.
    pub run_logs: RunLogs,
    /// Every stored api log line (agent.md 4.10 "Dòng log được lưu"), searched by admin.md 5.18.
    pub logs: Arc<dyn LogStore>,
    /// Model prices and the monthly cap (agent.md 4.11), for admin.md 5.15.
    pub pricing: Pricing,
    /// The SLO judged after each turn (agent.md 4.11).
    pub slo: Slo,
    /// Where a fired alert is posted (`ALERT_WEBHOOK_URL`); `None` here: nothing is sent.
    pub notifier: Option<Arc<dyn Notifier>>,
    /// Where finished turns are sent as traces (`HERMES_PHOENIX_ENDPOINT`); `None` here: nothing is
    /// sent.
    pub phoenix: Option<Arc<Phoenix>>,
    /// The time of the dashboard's window and of the SLO's checks; tests fix it.
    pub clock: Clock,
}

impl AppState {
    /// Mặc định: plan lưu trong bộ nhớ, bài đăng và hồ sơ du lịch trong Postgres (không có
    /// database thì 503), chưa có khoá kiểm tra token nên mọi request cần đăng nhập nhận 401,
    /// địa điểm và lịch sử chat của Agent ở Postgres, chưa có model nên /agent/* nhận 503,
    /// thời tiết từ Open-Meteo và Nager.Date, đường đi từ OSRM công khai với toạ độ trong
    /// Postgres (dựng client, chưa gửi request nào).
    pub fn new(db: Db) -> Self {
        Self {
            posts: Arc::new(PgPostStore::new(db.clone())),
            travel_profiles: Arc::new(PgTravelProfileStore::new(db.clone())),
            trips: Arc::new(PgTripStore::new(db.clone())),
            itineraries: Arc::new(PgItineraryStore::new(db.clone())),
            notebook: Arc::new(PgNotebookStore::new(db.clone())),
            sessions: Arc::new(PgSessionStore::new(db.clone())),
            companions: Arc::new(PgCompanionStore::new(db.clone())),
            companion_scores: Arc::new(ScoreCache::default()),
            messages: Arc::new(PgMessageStore::new(db.clone())),
            admin: Arc::new(PgAdminStore::new(db.clone())),
            directions: Arc::new(CachedDirections::new(
                Arc::new(OsrmSource::new(DEFAULT_OSRM_URL)),
                Arc::new(PgPlaceCoords::new(db.clone())),
                system_clock(),
            )),
            places: Arc::new(PgPlaceStore::new(db.clone())),
            conversations: Arc::new(PgConversationStore::new(db.clone())),
            traces: Arc::new(PgTraceStore::new(db.clone())),
            logs: Arc::new(PgLogStore::new(db.clone())),
            model: None,
            model_name: None,
            agent_deadline: agent::run::DEADLINE,
            agent_turn_timeout: routes::TURN_TIMEOUT,
            agent_planner: false,
            agent_turns: Arc::new(RunningTurns::default()),
            forecast_rules: false,
            agent_context_tokens: config::DEFAULT_AGENT_CONTEXT_TOKENS,
            prompt_log: None,
            db,
            started_at: Arc::new(Instant::now()),
            plans: Arc::new(InMemoryPlanStore::default()),
            auth: JwtVerifier::new(None),
            weather: Arc::new(CachedWeather::new(
                Arc::new(OpenMeteoSource::new()),
                system_clock(),
            )),
            run_logs: RunLogs::default(),
            pricing: Pricing::default(),
            slo: Slo::default(),
            notifier: None,
            phoenix: None,
            clock: system_clock(),
        }
    }

    pub fn with_plans(mut self, plans: Arc<dyn PlanStore>) -> Self {
        self.plans = plans;
        self
    }

    pub fn with_posts(mut self, posts: Arc<dyn PostStore>) -> Self {
        self.posts = posts;
        self
    }

    pub fn with_travel_profiles(mut self, travel_profiles: Arc<dyn TravelProfileStore>) -> Self {
        self.travel_profiles = travel_profiles;
        self
    }

    pub fn with_trips(mut self, trips: Arc<dyn TripStore>) -> Self {
        self.trips = trips;
        self
    }

    pub fn with_itineraries(mut self, itineraries: Arc<dyn ItineraryStore>) -> Self {
        self.itineraries = itineraries;
        self
    }

    pub fn with_notebook(mut self, notebook: Arc<dyn NotebookStore>) -> Self {
        self.notebook = notebook;
        self
    }

    pub fn with_sessions(mut self, sessions: Arc<dyn SessionStore>) -> Self {
        self.sessions = sessions;
        self
    }

    pub fn with_companions(mut self, companions: Arc<dyn CompanionStore>) -> Self {
        self.companions = companions;
        self
    }

    pub fn with_messages(mut self, messages: Arc<dyn MessageStore>) -> Self {
        self.messages = messages;
        self
    }

    pub fn with_admin(mut self, admin: Arc<dyn AdminStore>) -> Self {
        self.admin = admin;
        self
    }

    pub fn with_auth(mut self, auth: JwtVerifier) -> Self {
        self.auth = auth;
        self
    }

    pub fn with_places(mut self, places: Arc<dyn PlaceStore>) -> Self {
        self.places = places;
        self
    }

    pub fn with_conversations(mut self, conversations: Arc<dyn ConversationStore>) -> Self {
        self.conversations = conversations;
        self
    }

    /// A new, empty cache in front of `source`, reading the time from `clock`.
    pub fn with_weather(mut self, source: Arc<dyn WeatherSource>, clock: Clock) -> Self {
        self.weather = Arc::new(CachedWeather::new(source, clock));
        self.forecast_rules = true;
        self
    }

    /// A new, empty route cache in front of `source` and `coords`, reading the time from `clock`.
    pub fn with_directions(
        mut self,
        source: Arc<dyn RouteSource>,
        coords: Arc<dyn PlaceCoords>,
        clock: Clock,
    ) -> Self {
        self.directions = Arc::new(CachedDirections::new(source, coords, clock));
        self
    }

    pub fn with_model(mut self, model: Arc<dyn ChatModel>) -> Self {
        self.model = Some(model);
        self
    }

    /// The gateway's model name that traces record (`LLM_GATEWAY_MODEL`).
    pub fn with_model_name(mut self, name: impl Into<String>) -> Self {
        self.model_name = Some(name.into());
        self
    }

    pub fn with_traces(mut self, traces: Arc<dyn TraceStore>) -> Self {
        self.traces = traces;
        self
    }

    /// Only for tests of the deadline; production keeps the contract's 90 s.
    pub fn with_agent_deadline(mut self, deadline: Duration) -> Self {
        self.agent_deadline = deadline;
        self
    }

    /// Only for tests of the turn limit; production keeps the contract's 120 s.
    pub fn with_agent_turn_timeout(mut self, timeout: Duration) -> Self {
        self.agent_turn_timeout = timeout;
        self
    }

    pub fn with_forecast_rules(mut self, on: bool) -> Self {
        self.forecast_rules = on;
        self
    }

    /// The forecast days for the agent's `get_weather` and the `rain-outdoor` rule
    /// (docs/contract/agent.md sections 4.4 and 4.5); empty when there is none to read.
    pub async fn outlook(&self) -> Vec<weather::DayOutlook> {
        if self.forecast_rules {
            self.weather.outlook().await
        } else {
            Vec::new()
        }
    }

    /// The public holiday on `day` (`YYYY-MM-DD`), for the `public-holiday` warning
    /// (docs/contract/agent.md 4.5 "Ngày lễ"); `None` when it is none, cannot be read, or the
    /// forecast rules are off (no network in a test that injects no weather source).
    pub async fn holiday_on(&self, day: &str) -> Option<weather::HolidayView> {
        if !self.forecast_rules {
            return None;
        }
        let day = agent::model::parse_day(day)?;
        self.weather.holiday_on(day).await
    }

    pub fn with_agent_planner(mut self, planner: bool) -> Self {
        self.agent_planner = planner;
        self
    }

    pub fn with_agent_context_tokens(mut self, tokens: u64) -> Self {
        self.agent_context_tokens = tokens;
        self
    }

    /// The buffer a `RunLogLayer` fills (agent.md 4.10 `logs`).
    pub fn with_run_logs(mut self, run_logs: RunLogs) -> Self {
        self.run_logs = run_logs;
        self
    }

    pub fn with_logs(mut self, logs: Arc<dyn LogStore>) -> Self {
        self.logs = logs;
        self
    }

    pub fn with_pricing(mut self, pricing: Pricing) -> Self {
        self.pricing = pricing;
        self
    }

    pub fn with_slo(mut self, slo: Slo) -> Self {
        self.slo = slo;
        self
    }

    pub fn with_notifier(mut self, notifier: Arc<dyn Notifier>) -> Self {
        self.notifier = Some(notifier);
        self
    }

    /// The clock of the dashboard and the SLO checks; the turns keep their own start times.
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    /// Sends every finished agent turn to Phoenix.
    pub fn with_phoenix(mut self, config: PhoenixConfig) -> Self {
        self.phoenix = Some(Arc::new(Phoenix::new(config)));
        self
    }

    /// Appends every model request to `path` (contract section 4.9, `AGENT_PROMPT_LOG`).
    pub fn with_prompt_log(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.prompt_log = Some(Arc::new(PromptLog::new(path)));
        self
    }
}

pub fn build_app(config: &Config, state: AppState) -> Router {
    let origins: Vec<HeaderValue> = config
        .web_origins
        .iter()
        .filter_map(|o| o.parse().ok())
        .collect();
    // `allow_headers(Any)` answers `*`, which browsers never apply to `Authorization`:
    // name the request headers, and expose the response headers the web client reads.
    let cors = CorsLayer::new()
        .allow_origin(origins)
        .allow_methods(Any)
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            HeaderName::from_static("idempotency-key"),
        ])
        .expose_headers([
            HeaderName::from_static("idempotent-replayed"),
            header::WWW_AUTHENTICATE,
        ]);

    routes::router()
        .fallback(|| async { (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))) })
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
