//! The SLO and its alert (docs/contract/agent.md section 4.11), the model's cost, and the numbers
//! of the agent dashboard (docs/contract/admin.md 5.15). The numbers come from pure functions
//! (`slo::evaluate`, `metrics::compute`); `check_slo` runs after each recorded turn and only logs
//! what goes wrong: it never fails a turn or its message.

pub mod metrics;
pub mod phoenix;
pub mod slo;

use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use serde_json::json;
use tracing::Instrument;
use uuid::Uuid;

use crate::agent::trace_store::{NewAlert, TraceStore};

/// Section 4.11: the one rule of this version.
pub const TURN_LATENCY_RULE: &str = "turn-latency";
/// Section 4.11: the webhook gets this long; past it, the alert stays not `notified`.
pub const WEBHOOK_TIMEOUT: Duration = Duration::from_secs(5);

/// Section 4.11 "Chi phí model": prices per 1M tokens and the monthly cap, in micro-USD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pricing {
    pub input_micro_usd_per_m: i64,
    pub output_micro_usd_per_m: i64,
    pub cap_micro_usd: i64,
}

/// gemini-3.5-flash-lite: US$0.30 in, US$2.50 out per 1M tokens; the README's US$5 a month.
impl Default for Pricing {
    fn default() -> Self {
        Self {
            input_micro_usd_per_m: 300_000,
            output_micro_usd_per_m: 2_500_000,
            cap_micro_usd: 5_000_000,
        }
    }
}

/// Integers a JavaScript client reads stay within 2^53 − 1.
const MAX_SAFE: i64 = (1 << 53) - 1;

impl Pricing {
    /// What `prompt` and `completion` tokens cost, in micro-USD, rounded down.
    pub fn micro_usd(&self, prompt: u64, completion: u64) -> i64 {
        let price = |tokens: u64, per_m: i64| {
            u128::from(tokens).saturating_mul(u128::try_from(per_m.max(0)).unwrap_or(0))
        };
        let total = price(prompt, self.input_micro_usd_per_m)
            .saturating_add(price(completion, self.output_micro_usd_per_m))
            / 1_000_000;
        i64::try_from(total).unwrap_or(MAX_SAFE).min(MAX_SAFE)
    }
}

/// Section 4.11 SLO: `target_percent`% of the turns started in the last `window_minutes` end
/// within `turn_seconds`, judged once the window holds `min_turns` turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slo {
    pub turn_seconds: u32,
    pub target_percent: u32,
    pub window_minutes: u32,
    pub min_turns: u32,
}

impl Default for Slo {
    fn default() -> Self {
        Self {
            turn_seconds: 60,
            target_percent: 90,
            window_minutes: 60,
            min_turns: 5,
        }
    }
}

impl Slo {
    /// The start of the window that ends at `now`.
    pub fn window_from(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        now - TimeDelta::minutes(i64::from(self.window_minutes))
    }
}

pub type NotifyFuture<'a> = Pin<Box<dyn Future<Output = bool> + Send + 'a>>;

/// Where a fired alert is sent (section 4.11 `ALERT_WEBHOOK_URL`). `notify` gets the JSON body
/// and answers whether it was taken (2xx). Tests record the body instead of sending it.
pub trait Notifier: Send + Sync {
    fn notify(&self, body: String) -> NotifyFuture<'_>;
}

/// POSTs the body to a webhook (Discord's shape), within `WEBHOOK_TIMEOUT`.
pub struct WebhookNotifier {
    url: String,
    /// `None` when the TLS client could not be built; every alert then stays not `notified`.
    client: Option<reqwest::Client>,
}

impl WebhookNotifier {
    /// Builds the client once; sends nothing.
    pub fn new(url: impl Into<String>) -> Self {
        // reqwest is built with `rustls-no-provider`: install ring first, as `agent/llm.rs` does.
        // A second install returns Err and is harmless.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .timeout(WEBHOOK_TIMEOUT)
            .build()
            .inspect_err(|e| tracing::error!(error = %e, "building the alert webhook client"))
            .ok();
        Self {
            url: url.into(),
            client,
        }
    }
}

impl Notifier for WebhookNotifier {
    fn notify(&self, body: String) -> NotifyFuture<'_> {
        Box::pin(async move {
            let Some(client) = &self.client else {
                return false;
            };
            // The URL holds the webhook's secret: it is never logged.
            match client
                .post(&self.url)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body)
                .send()
                .await
            {
                Ok(res) if res.status().is_success() => true,
                Ok(res) => {
                    tracing::warn!(status = res.status().as_u16(), "the alert webhook refused");
                    false
                }
                Err(e) => {
                    tracing::warn!(error = %e.without_url(), "the alert webhook is unreachable");
                    false
                }
            }
        })
    }
}

/// Section 4.11: the webhook body of a fired alert. Only the rule, the numbers, the run id and
/// the time: never a name, an email or anything a user typed.
pub fn alert_body(alert: &NewAlert) -> String {
    let content = format!(
        "SLO alert {rule}: {value}% of {turns} agent turns in the last {minutes} min ended within \
         {seconds} s (target {target}%). Run {run}. Fired at {at}.",
        rule = alert.rule,
        value = alert.value_percent,
        turns = alert.turns_in_window,
        minutes = alert.window_minutes,
        seconds = alert.turn_seconds,
        target = alert.target_percent,
        run = alert.run_id,
        at = alert.fired_at.to_rfc3339_opts(SecondsFormat::Secs, true),
    );
    json!({ "content": content }).to_string()
}

/// Section 4.11, after run `run_id` was recorded at `now`: judges the SLO on its window, fires the
/// alert on a breach when none is open (with a `WARN` line and the webhook, spawned), and closes
/// the open one once the SLO holds again. Every failure is a warning.
pub async fn check_slo(
    traces: Arc<dyn TraceStore>,
    notifier: Option<Arc<dyn Notifier>>,
    slo: Slo,
    now: DateTime<Utc>,
    run_id: Uuid,
) {
    let durations = match traces.durations(slo.window_from(now), now).await {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!(error = ?e, "the SLO could not be read");
            return;
        }
    };
    let status = slo::evaluate(&durations, &slo);
    let Some(value_percent) = status.within_percent else {
        return;
    };
    if !status.breached {
        match traces.resolve_alert(TURN_LATENCY_RULE.into(), now).await {
            Ok(true) => tracing::info!(
                rule = TURN_LATENCY_RULE,
                value_percent,
                turns_in_window = status.turns_in_window,
                "slo alert resolved"
            ),
            Ok(false) => {}
            Err(e) => tracing::warn!(error = ?e, "the SLO alert could not be resolved"),
        }
        return;
    }
    let alert = NewAlert {
        rule: TURN_LATENCY_RULE.into(),
        fired_at: now,
        value_percent,
        target_percent: slo.target_percent,
        turn_seconds: slo.turn_seconds,
        window_minutes: slo.window_minutes,
        turns_in_window: status.turns_in_window,
        run_id,
    };
    let body = alert_body(&alert);
    let id = match traces.fire_alert(alert).await {
        Ok(Some(id)) => id,
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(error = ?e, "the SLO alert could not be saved");
            return;
        }
    };
    tracing::warn!(
        alert_id = %id,
        rule = TURN_LATENCY_RULE,
        value_percent,
        target_percent = slo.target_percent,
        turn_seconds = slo.turn_seconds,
        window_minutes = slo.window_minutes,
        turns_in_window = status.turns_in_window,
        "slo alert fired"
    );
    let Some(notifier) = notifier else {
        return;
    };
    tokio::spawn(
        async move {
            if notifier.notify(body).await
                && let Err(e) = traces.mark_notified(id).await
            {
                tracing::warn!(error = ?e, alert_id = %id, "the alert's notification was not saved");
            }
        }
        .in_current_span(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spend_is_integer_micro_usd_rounded_down() {
        let p = Pricing::default();
        // 1M prompt tokens: US$0.30; 1M completion tokens: US$2.50.
        assert_eq!(p.micro_usd(1_000_000, 0), 300_000);
        assert_eq!(p.micro_usd(0, 1_000_000), 2_500_000);
        // 402113 × 0.3 + 30551 × 2.5 = 120633.9 + 76377.5
        assert_eq!(p.micro_usd(402_113, 30_551), 197_011);
        assert_eq!(p.micro_usd(1, 0), 0);
        assert_eq!(p.micro_usd(u64::MAX, u64::MAX), MAX_SAFE);
    }

    #[test]
    fn the_webhook_body_is_discord_content_with_numbers_only() {
        let alert = NewAlert {
            rule: TURN_LATENCY_RULE.into(),
            fired_at: DateTime::parse_from_rfc3339("2026-12-23T08:15:02Z")
                .map(|t| t.with_timezone(&Utc))
                .unwrap_or_default(),
            value_percent: 60.0,
            target_percent: 90,
            turn_seconds: 60,
            window_minutes: 60,
            turns_in_window: 5,
            run_id: Uuid::nil(),
        };
        let body: serde_json::Value = serde_json::from_str(&alert_body(&alert)).unwrap_or_default();
        let content = body["content"].as_str().unwrap_or_default();
        assert!(content.contains("turn-latency"), "{content}");
        assert!(content.contains("60% of 5"), "{content}");
        assert!(content.contains(&Uuid::nil().to_string()), "{content}");
        assert!(content.contains("2026-12-23T08:15:02Z"), "{content}");
        assert_eq!(body.as_object().map(|o| o.len()), Some(1));
    }
}
