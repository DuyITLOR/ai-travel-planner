use std::sync::Arc;

use atp_api::{
    AppState,
    agent::llm::GatewayModel,
    auth::JwtVerifier,
    build_app,
    config::{
        Config, LlmGatewayConfig, agent_context_tokens_from_env, agent_planner_from_env,
        agent_prompt_log_from_env, alert_webhook_from_env, log_format_from_env, osrm_url_from_env,
        phoenix_from_env, pricing_from_env, slo_from_env,
    },
    db::Db,
    directions::{source::OsrmSource, store::PgPlaceCoords},
    logging::{JsonLayer, LogFormat, RunLogLayer, RunLogs, StoredLogLayer},
    logs::{
        pg::PgLogStore,
        writer::{self, LogWriter},
    },
    observe::WebhookNotifier,
    weather::system_clock,
};
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // .env chỉ dùng khi chạy local; trên Render biến môi trường đặt trong dashboard.
    dotenvy::dotenv().ok();
    // The subscriber starts before `Config`, so `LOG_FORMAT` is read first (agent.md 4.10).
    let (format, bad_format) = log_format_from_env();
    let filter = std::env::var("RUST_LOG")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .and_then(|v| EnvFilter::try_new(v).ok())
        .unwrap_or_else(|| "atp_api=info,tower_http=info".into());
    // Every turn's log lines are kept here until its trace is saved (agent.md 4.10 `logs`).
    let run_logs = RunLogs::default();
    // Every line is also queued for `api_logs` (agent.md 4.10 "Dòng log được lưu"); the lines of
    // startup wait in the queue until the writer below starts.
    let (log_sink, log_queue) = writer::channel(writer::QUEUE_LINES);
    let registry = tracing_subscriber::registry()
        .with(filter)
        .with(RunLogLayer::new(run_logs.clone()))
        .with(StoredLogLayer::new(log_sink));
    match format {
        LogFormat::Json => registry.with(JsonLayer::new(std::io::stdout)).init(),
        LogFormat::Text => registry.with(fmt::layer()).init(),
    }
    if let Some(value) = bad_format {
        tracing::warn!(%value, "LOG_FORMAT is neither json nor text: using json");
    }

    let config = Config::from_env()?;
    let db = Db::connect(config.database_url.as_deref())?;
    if db.pool().is_some() {
        let store = Arc::new(PgLogStore::new(db.clone()));
        tokio::spawn(LogWriter::new(log_queue, store, system_clock()).run());
    } else {
        // No database: closing the queue turns the stored layer into a no-op.
        drop(log_queue);
    }
    let osrm_url = osrm_url_from_env();
    tracing::info!(osrm = %osrm_url, "directions use OSRM");
    let slo = slo_from_env();
    tracing::info!(
        turn_seconds = slo.turn_seconds,
        target_percent = slo.target_percent,
        window_minutes = slo.window_minutes,
        min_turns = slo.min_turns,
        "agent turn SLO"
    );
    let mut state = AppState::new(db.clone())
        .with_run_logs(run_logs)
        .with_pricing(pricing_from_env())
        .with_slo(slo)
        .with_auth(JwtVerifier::from_env())
        .with_forecast_rules(true)
        .with_directions(
            Arc::new(OsrmSource::new(&osrm_url)),
            Arc::new(PgPlaceCoords::new(db)),
            system_clock(),
        );
    match LlmGatewayConfig::from_env() {
        Some(gateway) => {
            let planner = agent_planner_from_env();
            let context_tokens = agent_context_tokens_from_env();
            tracing::info!(
                model = %gateway.model,
                send_timeout = gateway.send_timeout,
                planner,
                context_tokens,
                "planning agent uses the LLM gateway"
            );
            state = state
                .with_model(Arc::new(GatewayModel::from_config(&gateway)?))
                .with_model_name(gateway.model.clone())
                .with_agent_planner(planner)
                .with_agent_context_tokens(context_tokens);
        }
        None => tracing::warn!(
            "LLM_GATEWAY_BASE_URL, LLM_GATEWAY_API_KEY or LLM_GATEWAY_MODEL is not set: /agent/* answers 503"
        ),
    }
    if let Some(path) = agent_prompt_log_from_env() {
        tracing::warn!(
            path = %path.display(),
            "AGENT_PROMPT_LOG is set: every model request is appended to this file"
        );
        state = state.with_prompt_log(path);
    }
    if let Some(url) = alert_webhook_from_env() {
        // The URL holds the webhook's secret: only that it is set is logged.
        tracing::info!("ALERT_WEBHOOK_URL is set: a fired SLO alert is posted to it");
        state = state.with_notifier(Arc::new(WebhookNotifier::new(url)));
    }
    if let Some(phoenix) = phoenix_from_env() {
        tracing::info!(
            project = %phoenix.project,
            capture = ?phoenix.capture,
            "HERMES_PHOENIX_ENDPOINT is set: every agent turn is sent to it as a trace"
        );
        state = state.with_phoenix(phoenix);
    }
    let app = build_app(&config, state);

    let listener = tokio::net::TcpListener::bind(("0.0.0.0", config.port)).await?;
    tracing::info!("api listening on http://localhost:{}", config.port);
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            tokio::signal::ctrl_c().await.ok();
        })
        .await?;
    Ok(())
}
