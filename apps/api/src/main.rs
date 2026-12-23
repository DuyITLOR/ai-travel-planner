use std::sync::Arc;

use atp_api::{
    AppState,
    agent::llm::GatewayModel,
    auth::JwtVerifier,
    build_app,
    config::{
        Config, LlmGatewayConfig, agent_context_tokens_from_env, agent_planner_from_env,
        agent_prompt_log_from_env, osrm_url_from_env,
    },
    db::Db,
    directions::{source::OsrmSource, store::PgPlaceCoords},
    weather::system_clock,
};
use tracing_subscriber::{EnvFilter, fmt};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // .env chỉ dùng khi chạy local; trên Render biến môi trường đặt trong dashboard.
    dotenvy::dotenv().ok();
    fmt()
        .with_env_filter(
            std::env::var("RUST_LOG")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .and_then(|v| EnvFilter::try_new(v).ok())
                .unwrap_or_else(|| "atp_api=info,tower_http=info".into()),
        )
        .init();

    let config = Config::from_env()?;
    let db = Db::connect(config.database_url.as_deref())?;
    let osrm_url = osrm_url_from_env();
    tracing::info!(osrm = %osrm_url, "directions use OSRM");
    let mut state = AppState::new(db.clone())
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
