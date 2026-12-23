//! Where the traces of agent turns live (docs/contract/agent.md section 4.10, table `agent_runs`)
//! and how admins read them with the conversations they belong to (docs/contract/admin.md 5.11,
//! 5.12). `PgTraceStore` (`trace_pg.rs`) in production, `InMemoryTraceStore` in tests (injected
//! with `AppState::with_traces`). Every read here is for an admin: the handler has checked
//! `is_admin` before calling. The same store answers the dashboard (admin.md 5.13) and keeps the
//! alerts of the SLO (agent.md 4.11, admin.md 5.14).

use std::{future::Future, pin::Pin, sync::Mutex};

use chrono::{DateTime, Duration, TimeZone, Utc};
use serde::Deserialize;
use uuid::Uuid;

use super::{
    conversations::{NewMessage, StoredMessage},
    trace::{RunRecord, Step, TracedRun, Turn},
};

/// admin.md 5.11: `limit` is 1–100, 50 when absent.
pub const LIST_DEFAULT: u32 = 50;
pub const LIST_MAX: u32 = 100;
/// admin.md 5.12: at most this many messages and runs of one conversation.
pub const MESSAGES_MAX: usize = 500;
pub const RUNS_MAX: usize = 200;
/// admin.md 5.13: at most this many runs of one window are read; a window past it is counted
/// from its oldest runs only, with a warning in the log.
pub const WINDOW_RUNS_MAX: usize = 50_000;
/// admin.md 5.14: at most this many alerts, newest first.
pub const ALERTS_MAX: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraceError {
    /// No database configured, or it cannot be reached.
    Unavailable,
    /// No conversation with this id.
    NotFound,
    Internal(String),
}

pub type TraceResult<T> = Result<T, TraceError>;
pub type TraceFuture<'a, T> = Pin<Box<dyn Future<Output = TraceResult<T>> + Send + 'a>>;

/// One conversation of admin.md 5.11.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TracedConversation {
    pub id: Uuid,
    pub title: String,
    pub user_id: Uuid,
    pub owner_name: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub message_count: u64,
    pub run_count: u64,
    pub last_outcome: Option<String>,
}

/// One conversation of admin.md 5.12 with its messages and runs.
#[derive(Debug, Clone, PartialEq)]
pub struct TracedConversationDetail {
    pub id: Uuid,
    pub title: String,
    pub user_id: Uuid,
    pub owner_name: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// In the order they were sent, at most `MESSAGES_MAX`.
    pub messages: Vec<StoredMessage>,
    /// Oldest `startedAt` first, at most `RUNS_MAX`.
    pub runs: Vec<TracedRun>,
}

/// What the dashboard (admin.md 5.13) reads of one run.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RunStat {
    pub conversation_id: Uuid,
    pub turn: Turn,
    pub started_at: DateTime<Utc>,
    pub elapsed_ms: u64,
    pub outcome: String,
    #[serde(default)]
    pub limit_hit: Option<String>,
    #[serde(default)]
    pub plan_seq: Option<u32>,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub repair_rounds: u64,
    pub steps: Vec<Step>,
}

impl From<&TracedRun> for RunStat {
    fn from(run: &TracedRun) -> Self {
        let r = &run.record;
        Self {
            conversation_id: r.conversation_id,
            turn: r.turn,
            started_at: r.started_at,
            elapsed_ms: r.elapsed_ms,
            outcome: r.outcome.clone(),
            limit_hit: run.limit_hit.clone(),
            plan_seq: run.plan_seq,
            prompt_tokens: r.prompt_tokens,
            completion_tokens: r.completion_tokens,
            repair_rounds: r.repair_rounds,
            steps: r.steps.clone(),
        }
    }
}

/// An alert of agent.md 4.11 about to fire.
#[derive(Debug, Clone, PartialEq)]
pub struct NewAlert {
    pub rule: String,
    pub fired_at: DateTime<Utc>,
    pub value_percent: f64,
    pub target_percent: u32,
    pub turn_seconds: u32,
    pub window_minutes: u32,
    pub turns_in_window: u64,
    /// The run whose end tripped it.
    pub run_id: Uuid,
}

/// One row of `agent_alerts` (admin.md 5.14).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AlertRecord {
    pub id: Uuid,
    pub rule: String,
    pub fired_at: DateTime<Utc>,
    pub resolved_at: Option<DateTime<Utc>>,
    pub value_percent: f64,
    pub target_percent: u32,
    pub turn_seconds: u32,
    pub window_minutes: u32,
    pub turns_in_window: u64,
    pub run_id: Uuid,
    pub notified: bool,
}

pub trait TraceStore: Send + Sync {
    /// Saves one run (section 4.10). The caller only logs a failure.
    fn record(&self, run: TracedRun) -> TraceFuture<'_, ()>;
    /// admin.md 5.11: every user's conversations, latest `updatedAt` first then by id, at most
    /// `limit`; with `id`, only the conversation with that id or with a run of that id.
    fn list(&self, limit: u32, id: Option<Uuid>) -> TraceFuture<'_, Vec<TracedConversation>>;
    /// admin.md 5.12.
    fn get(&self, id: Uuid) -> TraceFuture<'_, TracedConversationDetail>;
    /// admin.md 5.13: the runs with `from <= startedAt <= to`, oldest first, at most
    /// `WINDOW_RUNS_MAX`.
    fn window(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> TraceFuture<'_, Vec<RunStat>>;
    /// The prompt and completion tokens of the runs with `from <= startedAt <= to`.
    fn tokens(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> TraceFuture<'_, (u64, u64)>;
    /// agent.md 4.11: the `elapsedMs` of every run with `from <= startedAt <= to`.
    fn durations(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> TraceFuture<'_, Vec<u64>>;
    /// agent.md 4.11: saves `alert` unless an alert of its rule is open, in one atomic step.
    /// `Some(id)` when it was saved, `None` when one was already open.
    fn fire_alert(&self, alert: NewAlert) -> TraceFuture<'_, Option<Uuid>>;
    /// agent.md 4.11: closes the open alert of `rule` at `at`; whether there was one.
    fn resolve_alert(&self, rule: String, at: DateTime<Utc>) -> TraceFuture<'_, bool>;
    /// The webhook of alert `id` answered 2xx.
    fn mark_notified(&self, id: Uuid) -> TraceFuture<'_, ()>;
    /// admin.md 5.14: newest `firedAt` first, at most `limit`.
    fn alerts(&self, limit: usize) -> TraceFuture<'_, Vec<AlertRecord>>;
}

// ---------- in memory ----------

/// Conversations and runs kept in memory, for tests. The conversations are its own, given with
/// `with_conversation` and `with_message`; `record` adds runs whether or not it knows theirs.
#[derive(Default)]
pub struct InMemoryTraceStore {
    failing_writes: bool,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    conversations: Vec<Row>,
    runs: Vec<TracedRun>,
    alerts: Vec<AlertRecord>,
    clock: i64,
    last_message_id: i64,
}

struct Row {
    id: Uuid,
    user: Uuid,
    title: String,
    owner_name: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    messages: Vec<StoredMessage>,
}

impl Inner {
    fn tick(&mut self) -> DateTime<Utc> {
        self.clock += 1;
        Utc.with_ymd_and_hms(2026, 12, 23, 0, 0, 0)
            .single()
            .unwrap_or_default()
            + Duration::milliseconds(self.clock)
    }
}

fn ready<'a, T: Send + 'a>(r: TraceResult<T>) -> TraceFuture<'a, T> {
    Box::pin(std::future::ready(r))
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

impl InMemoryTraceStore {
    /// A store whose every `record` fails, like a database that refuses the row.
    pub fn failing_writes() -> Self {
        Self {
            failing_writes: true,
            inner: Mutex::default(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A conversation of `user`, whose display name is `owner_name`, with no message yet.
    pub fn with_conversation(
        self,
        user: Uuid,
        id: Uuid,
        title: &str,
        owner_name: Option<&str>,
    ) -> Self {
        {
            let mut inner = self.lock();
            let now = inner.tick();
            inner.conversations.push(Row {
                id,
                user,
                title: title.to_string(),
                owner_name: owner_name.map(str::to_string),
                created_at: now,
                updated_at: now,
                messages: Vec::new(),
            });
        }
        self
    }

    /// Adds `message` to conversation `id`, which becomes the latest updated.
    pub fn with_message(self, id: Uuid, message: NewMessage) -> Self {
        {
            let mut inner = self.lock();
            inner.last_message_id += 1;
            let stored = StoredMessage {
                id: inner.last_message_id,
                role: message.role,
                kind: message.kind,
                text: message.text,
                payload: message.payload,
                context_tokens: message.context_tokens,
                created_at: inner.tick(),
            };
            if let Some(row) = inner.conversations.iter_mut().find(|c| c.id == id) {
                row.updated_at = stored.created_at;
                row.messages.push(stored);
            }
        }
        self
    }

    /// A run as a row written before plans, limits and logs were recorded.
    pub fn with_run(self, run: RunRecord) -> Self {
        self.lock().runs.push(run.into());
        self
    }

    pub fn with_traced_run(self, run: TracedRun) -> Self {
        self.lock().runs.push(run);
        self
    }

    /// Every run recorded, in the order `record` saw them.
    pub fn runs(&self) -> Vec<RunRecord> {
        self.lock().runs.iter().map(|r| r.record.clone()).collect()
    }

    /// Every run recorded with its plan, limit and logs, in the order `record` saw them.
    pub fn traced_runs(&self) -> Vec<TracedRun> {
        self.lock().runs.clone()
    }

    /// Every alert, in the order they fired.
    pub fn alert_rows(&self) -> Vec<AlertRecord> {
        self.lock().alerts.clone()
    }

    fn in_window(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<TracedRun> {
        let mut runs: Vec<TracedRun> = self
            .lock()
            .runs
            .iter()
            .filter(|r| r.record.started_at >= from && r.record.started_at <= to)
            .cloned()
            .collect();
        runs.sort_by_key(|r| r.record.started_at);
        runs
    }
}

impl TraceStore for InMemoryTraceStore {
    fn record(&self, run: TracedRun) -> TraceFuture<'_, ()> {
        if self.failing_writes {
            return ready(Err(TraceError::Internal(
                "writes fail in this test store".into(),
            )));
        }
        self.lock().runs.push(run);
        ready(Ok(()))
    }

    fn list(&self, limit: u32, id: Option<Uuid>) -> TraceFuture<'_, Vec<TracedConversation>> {
        let inner = self.lock();
        let wanted = id.map(|id| {
            inner
                .runs
                .iter()
                .find(|r| r.record.run_id == id)
                .map_or(id, |r| r.record.conversation_id)
        });
        let mut out: Vec<TracedConversation> = inner
            .conversations
            .iter()
            .filter(|c| wanted.is_none_or(|w| w == c.id))
            .map(|c| {
                let runs: Vec<&RunRecord> = inner
                    .runs
                    .iter()
                    .map(|r| &r.record)
                    .filter(|r| r.conversation_id == c.id)
                    .collect();
                let last = runs
                    .iter()
                    .enumerate()
                    .max_by_key(|(i, r)| (r.started_at, *i))
                    .map(|(_, r)| r.outcome.clone());
                TracedConversation {
                    id: c.id,
                    title: c.title.clone(),
                    user_id: c.user,
                    owner_name: c.owner_name.clone(),
                    created_at: c.created_at,
                    updated_at: c.updated_at,
                    message_count: count(c.messages.len()),
                    run_count: count(runs.len()),
                    last_outcome: last,
                }
            })
            .collect();
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
        out.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
        ready(Ok(out))
    }

    fn get(&self, id: Uuid) -> TraceFuture<'_, TracedConversationDetail> {
        let inner = self.lock();
        let Some(c) = inner.conversations.iter().find(|c| c.id == id) else {
            return ready(Err(TraceError::NotFound));
        };
        let mut messages = c.messages.clone();
        messages.sort_by_key(|m| m.id);
        messages.truncate(MESSAGES_MAX);
        let mut runs: Vec<TracedRun> = inner
            .runs
            .iter()
            .filter(|r| r.record.conversation_id == id)
            .cloned()
            .collect();
        runs.sort_by_key(|r| r.record.started_at);
        runs.truncate(RUNS_MAX);
        ready(Ok(TracedConversationDetail {
            id: c.id,
            title: c.title.clone(),
            user_id: c.user,
            owner_name: c.owner_name.clone(),
            created_at: c.created_at,
            updated_at: c.updated_at,
            messages,
            runs,
        }))
    }

    fn window(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> TraceFuture<'_, Vec<RunStat>> {
        let mut runs: Vec<RunStat> = self.in_window(from, to).iter().map(RunStat::from).collect();
        runs.truncate(WINDOW_RUNS_MAX);
        ready(Ok(runs))
    }

    fn tokens(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> TraceFuture<'_, (u64, u64)> {
        let sum = self
            .in_window(from, to)
            .iter()
            .fold((0u64, 0u64), |(p, c), r| {
                (
                    p.saturating_add(r.record.prompt_tokens),
                    c.saturating_add(r.record.completion_tokens),
                )
            });
        ready(Ok(sum))
    }

    fn durations(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> TraceFuture<'_, Vec<u64>> {
        let ms = self
            .in_window(from, to)
            .iter()
            .map(|r| r.record.elapsed_ms)
            .collect();
        ready(Ok(ms))
    }

    fn fire_alert(&self, alert: NewAlert) -> TraceFuture<'_, Option<Uuid>> {
        let mut inner = self.lock();
        if inner
            .alerts
            .iter()
            .any(|a| a.rule == alert.rule && a.resolved_at.is_none())
        {
            return ready(Ok(None));
        }
        let id = Uuid::new_v4();
        inner.alerts.push(AlertRecord {
            id,
            rule: alert.rule,
            fired_at: alert.fired_at,
            resolved_at: None,
            value_percent: alert.value_percent,
            target_percent: alert.target_percent,
            turn_seconds: alert.turn_seconds,
            window_minutes: alert.window_minutes,
            turns_in_window: alert.turns_in_window,
            run_id: alert.run_id,
            notified: false,
        });
        ready(Ok(Some(id)))
    }

    fn resolve_alert(&self, rule: String, at: DateTime<Utc>) -> TraceFuture<'_, bool> {
        let mut inner = self.lock();
        let open = inner
            .alerts
            .iter_mut()
            .find(|a| a.rule == rule && a.resolved_at.is_none());
        let found = open.is_some();
        if let Some(alert) = open {
            alert.resolved_at = Some(at.max(alert.fired_at));
        }
        ready(Ok(found))
    }

    fn mark_notified(&self, id: Uuid) -> TraceFuture<'_, ()> {
        if let Some(alert) = self.lock().alerts.iter_mut().find(|a| a.id == id) {
            alert.notified = true;
        }
        ready(Ok(()))
    }

    fn alerts(&self, limit: usize) -> TraceFuture<'_, Vec<AlertRecord>> {
        let mut alerts = self.lock().alerts.clone();
        alerts.sort_by(|a, b| b.fired_at.cmp(&a.fired_at).then(a.id.cmp(&b.id)));
        alerts.truncate(limit);
        ready(Ok(alerts))
    }
}
