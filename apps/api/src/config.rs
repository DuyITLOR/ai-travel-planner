use std::env;

/// Cấu hình đọc từ biến môi trường (và file `.env` khi chạy local).
#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    /// Origin của web được gọi api, nhiều giá trị cách nhau bằng dấu phẩy.
    pub web_origins: Vec<String>,
    /// Chuỗi kết nối Postgres của Supabase.
    /// Để trống thì api vẫn chạy, `/health` báo `db = not_configured`.
    pub database_url: Option<String>,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        // Một biến để trống (như khi chép từ .env.example) được coi như chưa đặt.
        let var = |name: &str| env::var(name).ok().filter(|v| !v.trim().is_empty());
        let port = match var("PORT") {
            Some(v) => v
                .parse()
                .map_err(|_| anyhow::anyhow!("PORT không hợp lệ: {v}"))?,
            None => 4000,
        };
        let web_origins = var("WEB_ORIGIN")
            .unwrap_or_else(|| "http://localhost:3000".into())
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let database_url = var("DATABASE_URL");

        Ok(Self {
            port,
            web_origins,
            database_url,
        })
    }
}

/// The OpenAI-compatible gateway the planning agent calls (docs/contract/agent.md section 4.4).
/// Kept apart from `Config` so that a missing model never stops the api from starting:
/// `from_env` is `None` and the agent endpoints answer `503 agent-unavailable`.
#[derive(Clone)]
pub struct LlmGatewayConfig {
    /// `LLM_GATEWAY_BASE_URL`; `/chat/completions` is appended to it.
    pub base_url: String,
    /// `LLM_GATEWAY_API_KEY`. Never logged: `Debug` prints it redacted.
    pub api_key: String,
    /// `LLM_GATEWAY_MODEL`.
    pub model: String,
    /// `LLM_GATEWAY_SEND_TIMEOUT` (`1` or `true`; default off): add a top-level `timeout`
    /// member to each request. A LiteLLM proxy needs it, because it cuts each upstream call at
    /// its own default (30 s); OpenAI and Gemini's OpenAI-compat endpoint may refuse an
    /// unknown member with 400, so it is not sent unless asked for.
    pub send_timeout: bool,
}

impl std::fmt::Debug for LlmGatewayConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlmGatewayConfig")
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .field("model", &self.model)
            .field("send_timeout", &self.send_timeout)
            .finish()
    }
}

impl LlmGatewayConfig {
    /// All three required variables set and non-empty, or `None`.
    pub fn from_env() -> Option<Self> {
        let var = |name: &str| {
            env::var(name)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        Some(Self {
            base_url: var("LLM_GATEWAY_BASE_URL")?,
            api_key: var("LLM_GATEWAY_API_KEY")?,
            model: var("LLM_GATEWAY_MODEL")?,
            send_timeout: var("LLM_GATEWAY_SEND_TIMEOUT").is_some_and(|v| is_truthy(&v)),
        })
    }
}

/// `AGENT_PLANNER`: `plan` (the default) runs one planning call before the tool loop of
/// `/agent/suggest` (`agent::planner`); `loop` runs the loop alone, as before the planner.
pub fn agent_planner_from_env() -> bool {
    !env::var("AGENT_PLANNER").is_ok_and(|v| v.trim().eq_ignore_ascii_case("loop"))
}

/// The model's context window when `LLM_GATEWAY_CONTEXT_TOKENS` is not set: 64k.
pub const DEFAULT_AGENT_CONTEXT_TOKENS: u64 = 65_536;

/// `LLM_GATEWAY_CONTEXT_TOKENS`: the model's context window in tokens, the `limit` of
/// docs/contract/agent.md section 4.1 `context`. Unset is the default; anything but a positive
/// integer is the default too, with a warning.
pub fn agent_context_tokens_from_env() -> u64 {
    let Some(raw) = env::var("LLM_GATEWAY_CONTEXT_TOKENS")
        .ok()
        .filter(|v| !v.trim().is_empty())
    else {
        return DEFAULT_AGENT_CONTEXT_TOKENS;
    };
    // Over 2^53 − 1 the web could not read the `limit` exactly.
    match raw.trim().parse::<u64>() {
        Ok(n) if n > 0 && n <= crate::agent::model::MAX_SAFE_INT => n,
        _ => {
            tracing::warn!(
                value = %raw,
                default = DEFAULT_AGENT_CONTEXT_TOKENS,
                "LLM_GATEWAY_CONTEXT_TOKENS is not a positive integer: using the default"
            );
            DEFAULT_AGENT_CONTEXT_TOKENS
        }
    }
}

/// `AGENT_PROMPT_LOG`: a file every model request is appended to as one JSON line
/// (docs/contract/agent.md section 4.9). Unset or empty is `None`, the default: nothing is written.
pub fn agent_prompt_log_from_env() -> Option<std::path::PathBuf> {
    env::var("AGENT_PROMPT_LOG")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
}

/// `OSRM_URL`: the OSRM server behind `GET /directions` (docs/contract/directions.md). Unset
/// or empty is the public server. Kept out of `Config` so a missing value never stops the api.
pub fn osrm_url_from_env() -> String {
    env::var("OSRM_URL")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| crate::directions::source::DEFAULT_OSRM_URL.to_string())
}

/// `1` or `true` (any case); anything else, including an unset variable, is off.
fn is_truthy(v: &str) -> bool {
    v == "1" || v.eq_ignore_ascii_case("true")
}

/// `LOG_FORMAT` (docs/contract/agent.md section 4.10): `json` (the default) or `text`. Read before
/// the subscriber starts, so a value it does not know is returned to be warned about once it runs.
pub fn log_format_from_env() -> (crate::logging::LogFormat, Option<String>) {
    use crate::logging::LogFormat;
    let Some(raw) = env::var("LOG_FORMAT")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    else {
        return (LogFormat::Json, None);
    };
    if raw.eq_ignore_ascii_case("json") {
        (LogFormat::Json, None)
    } else if raw.eq_ignore_ascii_case("text") {
        (LogFormat::Text, None)
    } else {
        (LogFormat::Json, Some(raw))
    }
}

/// An integer variable within `range`; unset is `default`, anything else is `default` with a
/// warning (docs/contract/agent.md section 4.11: a bad value never stops the api).
fn int_from_env(name: &str, default: i64, range: std::ops::RangeInclusive<i64>) -> i64 {
    let Some(raw) = env::var(name).ok().filter(|v| !v.trim().is_empty()) else {
        return default;
    };
    match raw.trim().parse::<i64>() {
        Ok(n) if range.contains(&n) => n,
        _ => {
            tracing::warn!(
                variable = name,
                value = %raw,
                default,
                min = *range.start(),
                max = *range.end(),
                "not an integer in range: using the default"
            );
            default
        }
    }
}

/// Integers a JavaScript client reads stay within 2^53 − 1.
const MAX_SAFE_I64: i64 = (1 << 53) - 1;

/// `LLM_PRICE_INPUT_MICROUSD_PER_M`, `LLM_PRICE_OUTPUT_MICROUSD_PER_M`, `LLM_SPEND_CAP_MICROUSD`
/// (docs/contract/agent.md section 4.11 "Chi phí model"), integer micro-USD.
pub fn pricing_from_env() -> crate::observe::Pricing {
    let d = crate::observe::Pricing::default();
    crate::observe::Pricing {
        input_micro_usd_per_m: int_from_env(
            "LLM_PRICE_INPUT_MICROUSD_PER_M",
            d.input_micro_usd_per_m,
            0..=MAX_SAFE_I64,
        ),
        output_micro_usd_per_m: int_from_env(
            "LLM_PRICE_OUTPUT_MICROUSD_PER_M",
            d.output_micro_usd_per_m,
            0..=MAX_SAFE_I64,
        ),
        cap_micro_usd: int_from_env("LLM_SPEND_CAP_MICROUSD", d.cap_micro_usd, 1..=MAX_SAFE_I64),
    }
}

/// `SLO_TURN_SECONDS`, `SLO_TARGET_PERCENT`, `SLO_WINDOW_MINUTES`, `SLO_MIN_TURNS`
/// (docs/contract/agent.md section 4.11).
pub fn slo_from_env() -> crate::observe::Slo {
    let d = crate::observe::Slo::default();
    let get = |name: &str, default: u32, max: i64| {
        u32::try_from(int_from_env(name, i64::from(default), 1..=max)).unwrap_or(default)
    };
    crate::observe::Slo {
        // Up to an hour; the window up to the dashboard's 168 hours.
        turn_seconds: get("SLO_TURN_SECONDS", d.turn_seconds, 3600),
        target_percent: get("SLO_TARGET_PERCENT", d.target_percent, 100),
        window_minutes: get("SLO_WINDOW_MINUTES", d.window_minutes, 168 * 60),
        min_turns: get("SLO_MIN_TURNS", d.min_turns, 10_000),
    }
}

/// `HERMES_PHOENIX_*`: where finished agent turns are sent as traces (`observe::phoenix`). `None`,
/// the default, when `HERMES_PHOENIX_ENDPOINT` is unset or empty: nothing is sent.
pub fn phoenix_from_env() -> Option<crate::observe::phoenix::PhoenixConfig> {
    use crate::observe::phoenix::{Capture, DEFAULT_PROJECT, PhoenixConfig};
    let var = |name: &str| {
        env::var(name)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    Some(PhoenixConfig {
        endpoint: var("HERMES_PHOENIX_ENDPOINT")?,
        api_key: var("HERMES_PHOENIX_API_KEY"),
        project: var("HERMES_PHOENIX_PROJECT").unwrap_or_else(|| DEFAULT_PROJECT.into()),
        capture: Capture::parse(&var("HERMES_PHOENIX_CAPTURE").unwrap_or_default()),
    })
}

/// `ALERT_WEBHOOK_URL` (docs/contract/agent.md section 4.11): where a fired alert is posted.
/// Unset or empty is `None`, the default: no request is ever sent. Never logged.
pub fn alert_webhook_from_env() -> Option<String> {
    env::var("ALERT_WEBHOOK_URL")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}
