//! The numbers of the agent dashboard (docs/contract/admin.md 5.13), as a pure function over the
//! runs of the window, so every number is tested without a database.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Datelike, DurationRound, TimeDelta, Utc};
use serde_json::Value;
use uuid::Uuid;

use super::{
    Pricing, Slo,
    slo::{self, SloStatus},
};
use crate::agent::{
    trace::{
        LIMIT_DEADLINE, LIMIT_PLAN_SPENT, LIMIT_REPAIRS, LIMIT_SERVER_SCHEDULE, LIMIT_TOOL_CALLS,
        REPAIR, TOOL, Turn,
    },
    trace_store::RunStat,
};

/// p50 and p90 in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Percentiles {
    pub p50: f64,
    pub p90: f64,
}

/// admin.md 5.13 `limitStops`: runs by `limitHit`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LimitStops {
    pub tool_calls: u64,
    pub deadline: u64,
    pub repairs: u64,
    pub plan_spent: u64,
    pub server_schedule: u64,
}

/// What admin.md 5.13 answers, before it is written as JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct Metrics {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub hours: u32,
    pub turns: u64,
    pub plans: u64,
    /// Oldest hour first; hours without a plan are left out.
    pub plans_per_hour: Vec<(DateTime<Utc>, u64)>,
    pub plan_seconds: Option<Percentiles>,
    pub turn_seconds: Option<Percentiles>,
    pub tool_calls_total: u64,
    pub tool_calls_well_formed: u64,
    pub repair_rounds_total: u64,
    pub runs_with_repairs: u64,
    pub violations_blocked_total: u64,
    /// Most first, then by rule.
    pub violations_by_rule: Vec<(String, u64)>,
    pub limit_stops: LimitStops,
    /// Most first, then by outcome.
    pub outcomes: Vec<(String, u64)>,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub window_micro_usd: i64,
    pub month_micro_usd: i64,
    pub cap_micro_usd: i64,
    pub slo: Slo,
    pub slo_status: SloStatus,
}

/// The window the dashboard counts over and what it needs besides its runs.
#[derive(Debug, Clone, Copy)]
pub struct Window {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
    pub hours: u32,
}

/// The tokens of the month so far, the SLO's own window and the prices.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    pub pricing: Pricing,
    /// Prompt and completion tokens since the start of the UTC month.
    pub month_tokens: (u64, u64),
    pub slo: Slo,
    /// The `elapsedMs` of the turns in the SLO's window, which ends at `Window::to`.
    pub slo_durations: &'a [u64],
}

/// The first instant of the UTC month of `t`.
pub fn month_start(t: DateTime<Utc>) -> DateTime<Utc> {
    let day = t.date_naive();
    let first = day.with_day0(0).unwrap_or(day);
    first.and_hms_opt(0, 0, 0).unwrap_or_default().and_utc()
}

/// Nearest-rank percentile of `sorted` milliseconds, in seconds.
fn percentile(sorted: &[u64], p: u64) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    let rank = (u64::try_from(n).unwrap_or(u64::MAX).saturating_mul(p)).div_ceil(100);
    let index = usize::try_from(rank.max(1) - 1).unwrap_or(0).min(n - 1);
    let ms = sorted.get(index).copied().unwrap_or(0);
    // A turn's `elapsedMs` is an `integer` column: it fits in a u32.
    u32::try_from(ms).map_or(f64::from(u32::MAX), f64::from) / 1000.0
}

fn percentiles(mut ms: Vec<u64>) -> Option<Percentiles> {
    if ms.is_empty() {
        return None;
    }
    ms.sort_unstable();
    Some(Percentiles {
        p50: percentile(&ms, 50),
        p90: percentile(&ms, 90),
    })
}

fn sorted_counts(map: HashMap<String, u64>) -> Vec<(String, u64)> {
    let mut list: Vec<(String, u64)> = map.into_iter().collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list
}

/// A plan of admin.md 5.13: its turns in the window, and when its first schedule turn began.
#[derive(Default)]
struct Plan {
    elapsed_ms: u64,
    first_schedule: Option<DateTime<Utc>>,
}

/// admin.md 5.13 from the runs of `window` (oldest first, as the store returns them).
pub fn compute(runs: &[RunStat], window: Window, ctx: Context<'_>) -> Metrics {
    let mut plans: HashMap<(Uuid, u32), Plan> = HashMap::new();
    let mut tool_calls_total = 0u64;
    let mut tool_calls_well_formed = 0u64;
    let mut repair_rounds_total = 0u64;
    let mut runs_with_repairs = 0u64;
    let mut violations: HashMap<String, u64> = HashMap::new();
    let mut limit_stops = LimitStops::default();
    let mut outcomes: HashMap<String, u64> = HashMap::new();
    let (mut prompt_tokens, mut completion_tokens) = (0u64, 0u64);

    for run in runs {
        if let Some(seq) = run.plan_seq {
            let plan = plans.entry((run.conversation_id, seq)).or_default();
            plan.elapsed_ms = plan.elapsed_ms.saturating_add(run.elapsed_ms);
            if run.turn == Turn::Schedule {
                plan.first_schedule = Some(
                    plan.first_schedule
                        .map_or(run.started_at, |t| t.min(run.started_at)),
                );
            }
        }
        for step in &run.steps {
            if step.kind == TOOL {
                tool_calls_total += 1;
                tool_calls_well_formed += u64::from(step.ok);
            } else if step.kind == REPAIR
                && let Some(rules) = step.detail.get("rules").and_then(Value::as_array)
            {
                for rule in rules.iter().filter_map(Value::as_str) {
                    *violations.entry(rule.to_string()).or_default() += 1;
                }
            }
        }
        repair_rounds_total = repair_rounds_total.saturating_add(run.repair_rounds);
        runs_with_repairs += u64::from(run.repair_rounds > 0);
        match run.limit_hit.as_deref() {
            Some(LIMIT_TOOL_CALLS) => limit_stops.tool_calls += 1,
            Some(LIMIT_DEADLINE) => limit_stops.deadline += 1,
            Some(LIMIT_REPAIRS) => limit_stops.repairs += 1,
            Some(LIMIT_PLAN_SPENT) => limit_stops.plan_spent += 1,
            Some(LIMIT_SERVER_SCHEDULE) => limit_stops.server_schedule += 1,
            _ => {}
        }
        *outcomes.entry(run.outcome.clone()).or_default() += 1;
        prompt_tokens = prompt_tokens.saturating_add(run.prompt_tokens);
        completion_tokens = completion_tokens.saturating_add(run.completion_tokens);
    }

    // A plan counts once one of its schedule turns is in the window.
    let finished: Vec<&Plan> = plans
        .values()
        .filter(|p| p.first_schedule.is_some())
        .collect();
    let mut per_hour: BTreeMap<DateTime<Utc>, u64> = BTreeMap::new();
    for plan in &finished {
        if let Some(at) = plan.first_schedule {
            let hour = at.duration_trunc(TimeDelta::hours(1)).unwrap_or(at);
            *per_hour.entry(hour).or_default() += 1;
        }
    }
    let violations_blocked_total = violations.values().sum();
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);

    Metrics {
        from: window.from,
        to: window.to,
        hours: window.hours,
        turns: count(runs.len()),
        plans: count(finished.len()),
        plans_per_hour: per_hour.into_iter().collect(),
        plan_seconds: percentiles(finished.iter().map(|p| p.elapsed_ms).collect()),
        turn_seconds: percentiles(runs.iter().map(|r| r.elapsed_ms).collect()),
        tool_calls_total,
        tool_calls_well_formed,
        repair_rounds_total,
        runs_with_repairs,
        violations_blocked_total,
        violations_by_rule: sorted_counts(violations),
        limit_stops,
        outcomes: sorted_counts(outcomes),
        prompt_tokens,
        completion_tokens,
        window_micro_usd: ctx.pricing.micro_usd(prompt_tokens, completion_tokens),
        month_micro_usd: ctx
            .pricing
            .micro_usd(ctx.month_tokens.0, ctx.month_tokens.1),
        cap_micro_usd: ctx.pricing.cap_micro_usd,
        slo: ctx.slo,
        slo_status: slo::evaluate(ctx.slo_durations, &ctx.slo),
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use serde_json::json;

    use super::*;
    use crate::agent::trace::Step;

    fn at(h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 23, h, m, 0)
            .single()
            .unwrap_or_default()
    }

    fn step(kind: &str, ok: bool, detail: Value) -> Step {
        Step {
            seq: 0,
            kind: kind.into(),
            name: kind.into(),
            start_ms: 0,
            duration_ms: 0,
            ok,
            detail,
        }
    }

    fn run(
        conversation: u128,
        plan: Option<u32>,
        turn: Turn,
        started: DateTime<Utc>,
        ms: u64,
    ) -> RunStat {
        RunStat {
            conversation_id: Uuid::from_u128(conversation),
            turn,
            started_at: started,
            elapsed_ms: ms,
            outcome: if turn == Turn::Schedule {
                "complete"
            } else {
                "candidates"
            }
            .into(),
            limit_hit: None,
            plan_seq: plan,
            prompt_tokens: 1000,
            completion_tokens: 100,
            repair_rounds: 0,
            steps: Vec::new(),
        }
    }

    fn window() -> Window {
        Window {
            from: at(0, 0),
            to: at(23, 0),
            hours: 23,
        }
    }

    fn ctx(durations: &[u64]) -> Context<'_> {
        Context {
            pricing: Pricing::default(),
            month_tokens: (1_000_000, 1_000_000),
            slo: Slo::default(),
            slo_durations: durations,
        }
    }

    #[test]
    fn plans_are_counted_once_their_schedule_ran_and_timed_over_their_turns() {
        let mut repaired = run(1, Some(0), Turn::Schedule, at(8, 20), 9_000);
        repaired.repair_rounds = 2;
        repaired.limit_hit = Some(LIMIT_REPAIRS.into());
        repaired.steps = vec![
            step(TOOL, true, json!({ "seeded": true })),
            step(TOOL, false, json!({ "error": "x" })),
            step(
                REPAIR,
                true,
                json!({ "rules": ["overlap", "outside-opening-hours"] }),
            ),
            step(REPAIR, true, json!({ "rules": ["overlap"] })),
        ];
        let runs = vec![
            run(1, Some(0), Turn::Suggest, at(8, 10), 5_000),
            run(1, Some(0), Turn::Suggest, at(8, 15), 6_000),
            repaired,
            // A plan without a schedule yet is not a plan of the dashboard.
            run(1, Some(1), Turn::Suggest, at(9, 0), 4_000),
            // A run recorded before `planSeq` is left out of the plans.
            run(2, None, Turn::Schedule, at(9, 5), 70_000),
            run(3, Some(0), Turn::Suggest, at(10, 40), 3_000),
            run(3, Some(0), Turn::Schedule, at(10, 50), 2_000),
        ];
        let m = compute(&runs, window(), ctx(&[]));
        assert_eq!(m.turns, 7);
        assert_eq!(m.plans, 2);
        assert_eq!(m.plans_per_hour, vec![(at(8, 0), 1), (at(10, 0), 1)]);
        assert_eq!(
            m.plan_seconds,
            Some(Percentiles {
                p50: 5.0,
                p90: 20.0
            }),
            "20 s and 5 s of agent time"
        );
        let turn = m.turn_seconds.unwrap_or(Percentiles { p50: 0.0, p90: 0.0 });
        assert_eq!((turn.p50, turn.p90), (5.0, 70.0));
        assert_eq!((m.tool_calls_total, m.tool_calls_well_formed), (2, 1));
        assert_eq!((m.repair_rounds_total, m.runs_with_repairs), (2, 1));
        assert_eq!(m.violations_blocked_total, 3);
        assert_eq!(
            m.violations_by_rule,
            vec![("overlap".into(), 2), ("outside-opening-hours".into(), 1)]
        );
        assert_eq!(m.limit_stops.repairs, 1);
        assert_eq!(
            m.outcomes,
            vec![("candidates".into(), 4), ("complete".into(), 3)]
        );
        assert_eq!((m.prompt_tokens, m.completion_tokens), (7000, 700));
        // 7000 × 0.3 + 700 × 2.5 = 2100 + 1750 micro-USD.
        assert_eq!(m.window_micro_usd, 3850);
        assert_eq!(m.month_micro_usd, 2_800_000);
        assert_eq!(m.cap_micro_usd, 5_000_000);
    }

    #[test]
    fn an_empty_window_has_no_percentiles_and_no_judged_slo() {
        let m = compute(&[], window(), ctx(&[]));
        assert_eq!((m.turns, m.plans), (0, 0));
        assert_eq!(m.plan_seconds, None);
        assert_eq!(m.turn_seconds, None);
        assert_eq!(m.slo_status.within_percent, None);
        assert!(!m.slo_status.breached);
    }

    #[test]
    fn the_slo_is_judged_on_its_own_window() {
        let m = compute(&[], window(), ctx(&[1_000, 1_000, 1_000, 61_000, 61_000]));
        assert_eq!(m.slo_status.turns_in_window, 5);
        assert_eq!(m.slo_status.within_percent, Some(60.0));
        assert!(m.slo_status.breached);
    }

    #[test]
    fn the_month_starts_on_the_first_at_midnight_utc() {
        assert_eq!(
            month_start(at(23, 0)),
            Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0)
                .single()
                .unwrap_or_default()
        );
    }

    #[test]
    fn nearest_rank_percentiles() {
        assert_eq!(percentile(&[1000], 90), 1.0);
        assert_eq!(percentile(&[1000, 2000, 3000, 4000], 50), 2.0);
        assert_eq!(percentile(&[1000, 2000, 3000, 4000], 90), 4.0);
    }
}
