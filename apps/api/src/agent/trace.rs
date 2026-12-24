//! The trace of one agent turn (docs/contract/agent.md section 4.10): each model call, tool call,
//! run of the rules and repair round, with its time from the start of the turn. The route keeps a
//! clone of the `Trace` it hands the run, so the steps made before `agent_turn_timeout` dropped
//! the run are still there to save. No step holds a prompt, a message or anything the user typed:
//! only names, times, token counts and rule codes.

use std::sync::{Arc, Mutex, MutexGuard};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::time::Instant;
use uuid::Uuid;

use super::llm::Usage;
use crate::logging::LogLine;

/// Section 4.10 `kind` of a step.
pub const MODEL: &str = "model";
pub const TOOL: &str = "tool";
pub const VALIDATOR: &str = "validator";
pub const REPAIR: &str = "repair";

/// Section 4.10 `limitHit`: the limit that stopped a turn.
/// A tool call refused: past the plan's 12, or past the 7 of its suggest turns.
pub const LIMIT_TOOL_CALLS: &str = "tool-calls";
/// The plan's 90 seconds ran out.
pub const LIMIT_DEADLINE: &str = "deadline";
/// The 2 repair rounds ran out while the schedule still broke a rule.
pub const LIMIT_REPAIRS: &str = "repairs";
/// The plan's suggest share was spent when the turn began.
pub const LIMIT_PLAN_SPENT: &str = "plan-spent";
/// The server built the schedule by code.
pub const LIMIT_SERVER_SCHEDULE: &str = "server-schedule";

/// The turn a run belongs to: section 4.1 or 4.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Turn {
    Suggest,
    Schedule,
}

impl Turn {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Suggest => "suggest",
            Self::Schedule => "schedule",
        }
    }
}

/// One step as `agent_runs.steps` stores it (section 4.10 table).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub seq: u32,
    pub kind: String,
    pub name: String,
    pub start_ms: u64,
    pub duration_ms: u64,
    pub ok: bool,
    pub detail: Value,
}

/// How a tool call of section 4.4 was answered, for its step's `detail`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolStep {
    /// The server ran it (the planner's searches, the schedule's opening calls).
    pub seeded: bool,
    /// Answered with the result of the same call made before.
    pub cached: bool,
    /// Not run: past the 12 tool calls, or on a turn without tools.
    pub refused: bool,
    /// Why the arguments were refused; `Some` exactly when the structure was wrong.
    pub error: Option<String>,
}

impl ToolStep {
    pub fn seeded() -> Self {
        Self {
            seeded: true,
            ..Self::default()
        }
    }

    pub fn cached() -> Self {
        Self {
            cached: true,
            ..Self::default()
        }
    }

    pub fn refused(error: Option<String>) -> Self {
        Self {
            refused: true,
            error,
            ..Self::default()
        }
    }

    pub fn bad_arguments(error: String) -> Self {
        Self {
            error: Some(error),
            ..Self::default()
        }
    }

    fn detail(&self) -> Value {
        let mut detail = Map::new();
        for (key, on) in [
            ("seeded", self.seeded),
            ("cached", self.cached),
            ("refused", self.refused),
        ] {
            if on {
                detail.insert(key.into(), Value::Bool(true));
            }
        }
        if let Some(error) = &self.error {
            detail.insert("error".into(), Value::String(error.clone()));
        }
        Value::Object(detail)
    }
}

/// The steps of one turn so far. Cloning shares them.
#[derive(Debug, Clone)]
pub struct Trace {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Debug)]
struct Inner {
    started: Instant,
    steps: Vec<Step>,
    outcome: Option<&'static str>,
    limit_hit: Option<&'static str>,
}

impl Default for Trace {
    fn default() -> Self {
        Self::new()
    }
}

fn millis(from: Instant, to: Instant) -> u64 {
    u64::try_from(to.saturating_duration_since(from).as_millis()).unwrap_or(u64::MAX)
}

impl Trace {
    /// A trace whose `startMs` count from now: the start of the turn.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                started: Instant::now(),
                steps: Vec::new(),
                outcome: None,
                limit_hit: None,
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(&self, kind: &str, name: String, start: Instant, ok: bool, detail: Value) {
        self.push_until(kind, name, start, Instant::now(), ok, detail);
    }

    fn push_until(
        &self,
        kind: &str,
        name: String,
        start: Instant,
        end: Instant,
        ok: bool,
        detail: Value,
    ) {
        let mut inner = self.lock();
        let seq = u32::try_from(inner.steps.len()).unwrap_or(u32::MAX);
        let start_ms = millis(inner.started, start);
        inner.steps.push(Step {
            seq,
            kind: kind.to_string(),
            name,
            start_ms,
            duration_ms: millis(start, end),
            ok,
            detail,
        });
    }

    /// A request to the gateway that began at `start`; `outcome` is the `model call` log's.
    pub fn model_call(&self, start: Instant, outcome: &str, usage: Option<&Usage>) {
        let ok = matches!(outcome, "tool-calls" | "text");
        self.push(
            MODEL,
            "model call".into(),
            start,
            ok,
            json!({
                "outcome": outcome,
                "promptTokens": usage.map(|u| u.prompt_tokens),
                "completionTokens": usage.map(|u| u.completion_tokens),
            }),
        );
    }

    /// A tool call that began at `start`; its structure was right unless `how.error` says why not.
    pub fn tool_call(&self, name: &str, start: Instant, how: ToolStep) {
        let ok = how.error.is_none();
        self.push(TOOL, name.to_string(), start, ok, how.detail());
    }

    /// A tool call that ran from `start` to `end`, for calls timed as a batch.
    pub fn tool_call_until(&self, name: &str, start: Instant, end: Instant, how: ToolStep) {
        let ok = how.error.is_none();
        self.push_until(TOOL, name.to_string(), start, end, ok, how.detail());
    }

    /// The rules of section 4.5 run on one schedule from `start`, with the rule codes they found.
    pub fn validator(&self, start: Instant, violations: &[&str]) {
        self.push(
            VALIDATOR,
            "validate".into(),
            start,
            violations.is_empty(),
            json!({ "violations": violations }),
        );
    }

    /// Repair round `round` (from 1): a schedule sent back to the model with these rule codes.
    pub fn repair(&self, round: usize, rules: &[&str]) {
        self.push(
            REPAIR,
            format!("repair round {round}"),
            Instant::now(),
            true,
            json!({ "rules": rules }),
        );
    }

    /// The `outcome` of the run's `agent run` log line.
    pub fn set_outcome(&self, outcome: &'static str) {
        self.lock().outcome = Some(outcome);
    }

    /// Section 4.10 `limitHit`: the first limit the turn reached; a later one never replaces it.
    pub fn set_limit(&self, limit: &'static str) {
        self.lock().limit_hit.get_or_insert(limit);
    }

    /// What the turn has recorded so far, with its totals counted from the steps.
    pub fn summary(&self) -> TraceSummary {
        let inner = self.lock();
        let count = |kind: &str| inner.steps.iter().filter(|s| s.kind == kind).count();
        let tokens = |key: &str| {
            inner
                .steps
                .iter()
                .filter(|s| s.kind == MODEL)
                .filter_map(|s| s.detail.get(key).and_then(Value::as_u64))
                .fold(0u64, u64::saturating_add)
        };
        let tool_calls = inner
            .steps
            .iter()
            .filter(|s| s.kind == TOOL && s.detail.get("refused").is_none())
            .count();
        TraceSummary {
            elapsed_ms: millis(inner.started, Instant::now()),
            outcome: inner.outcome,
            limit_hit: inner.limit_hit,
            tool_calls,
            model_calls: count(MODEL),
            repair_rounds: count(REPAIR),
            prompt_tokens: tokens("promptTokens"),
            completion_tokens: tokens("completionTokens"),
            steps: inner.steps.clone(),
        }
    }
}

/// A trace read at the end of its turn. `tool_calls` leaves refused calls out, like the
/// `toolCalls` the turn's message stores.
#[derive(Debug, Clone, PartialEq)]
pub struct TraceSummary {
    pub elapsed_ms: u64,
    /// `None` when the run never finished (it was dropped at `agent_turn_timeout`).
    pub outcome: Option<&'static str>,
    /// Section 4.10 `limitHit`; `None` when no limit stopped the turn.
    pub limit_hit: Option<&'static str>,
    pub tool_calls: usize,
    pub model_calls: usize,
    pub repair_rounds: usize,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub steps: Vec<Step>,
}

/// One row of `agent_runs` (section 4.10).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RunRecord {
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    pub user_id: Uuid,
    pub turn: Turn,
    /// The agent message that ended the turn; `None` when it could not be saved.
    pub message_id: Option<i64>,
    pub started_at: DateTime<Utc>,
    pub elapsed_ms: u64,
    pub outcome: String,
    /// The gateway's model (`LLM_GATEWAY_MODEL`); `None` when not configured.
    pub model: Option<String>,
    pub tool_calls: u64,
    pub model_calls: u64,
    pub repair_rounds: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub steps: Vec<Step>,
}

/// Who and what a run was, known before it starts.
#[derive(Debug, Clone)]
pub struct RunMeta {
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    pub user_id: Uuid,
    pub turn: Turn,
    pub started_at: DateTime<Utc>,
    pub model: Option<String>,
    /// Section 4.10 `planSeq`: which plan of the conversation the turn belongs to (4.4).
    pub plan_seq: u32,
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

impl RunRecord {
    pub fn new(
        meta: RunMeta,
        summary: TraceSummary,
        outcome: &str,
        message_id: Option<i64>,
    ) -> Self {
        Self {
            run_id: meta.run_id,
            conversation_id: meta.conversation_id,
            user_id: meta.user_id,
            turn: meta.turn,
            message_id,
            started_at: meta.started_at,
            elapsed_ms: summary.elapsed_ms,
            outcome: outcome.to_string(),
            model: meta.model,
            tool_calls: count(summary.tool_calls),
            model_calls: count(summary.model_calls),
            repair_rounds: count(summary.repair_rounds),
            prompt_tokens: summary.prompt_tokens,
            completion_tokens: summary.completion_tokens,
            steps: summary.steps,
        }
    }
}

/// A run with what section 4.10 added to `agent_runs` after its first version: the plan, the
/// limit that stopped it and its log lines. Rows written before carry the defaults.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TracedRun {
    #[serde(flatten)]
    pub record: RunRecord,
    /// `None` for a run recorded before `plan_seq` existed.
    #[serde(default)]
    pub plan_seq: Option<u32>,
    #[serde(default)]
    pub limit_hit: Option<String>,
    #[serde(default)]
    pub logs: Vec<LogLine>,
}

impl From<RunRecord> for TracedRun {
    /// A run as a row written before plans, limits and logs were recorded.
    fn from(record: RunRecord) -> Self {
        Self {
            record,
            plan_seq: None,
            limit_hit: None,
            logs: Vec::new(),
        }
    }
}

impl TracedRun {
    /// The row a finished turn writes: its record, its plan, its limit and its captured logs.
    pub fn finished(
        meta: RunMeta,
        summary: TraceSummary,
        outcome: &str,
        message_id: Option<i64>,
        logs: Vec<LogLine>,
    ) -> Self {
        let plan_seq = Some(meta.plan_seq);
        let limit_hit = summary.limit_hit.map(str::to_string);
        Self {
            record: RunRecord::new(meta, summary, outcome, message_id),
            plan_seq,
            limit_hit,
            logs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_numbered_and_totals_come_from_them() {
        let trace = Trace::new();
        let start = Instant::now();
        trace.tool_call("get_menu", start, ToolStep::seeded());
        trace.model_call(
            start,
            "text",
            Some(&Usage {
                prompt_tokens: 100,
                completion_tokens: 20,
            }),
        );
        trace.tool_call("validate_plan", start, ToolStep::refused(None));
        trace.tool_call("get_menu", start, ToolStep::bad_arguments("x".into()));
        trace.validator(start, &["overlap"]);
        trace.repair(1, &["overlap"]);
        let s = trace.clone().summary();
        let seqs: Vec<u32> = s.steps.iter().map(|s| s.seq).collect();
        assert_eq!(seqs, [0, 1, 2, 3, 4, 5]);
        assert_eq!(s.tool_calls, 2, "the refused call is not counted");
        assert_eq!((s.model_calls, s.repair_rounds), (1, 1));
        assert_eq!((s.prompt_tokens, s.completion_tokens), (100, 20));
        assert!(!s.steps[3].ok);
        assert_eq!(s.steps[3].detail, json!({ "error": "x" }));
        assert_eq!(s.steps[0].detail, json!({ "seeded": true }));
        assert_eq!(s.steps[5].name, "repair round 1");
        assert_eq!(s.limit_hit, None);
    }

    #[test]
    fn the_first_limit_is_kept() {
        let trace = Trace::new();
        trace.set_limit(LIMIT_TOOL_CALLS);
        trace.set_limit(LIMIT_SERVER_SCHEDULE);
        assert_eq!(trace.summary().limit_hit, Some(LIMIT_TOOL_CALLS));
    }
}
