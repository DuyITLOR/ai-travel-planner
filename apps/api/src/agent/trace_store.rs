//! Where the traces of agent turns live (docs/contract/agent.md section 4.10, table `agent_runs`)
//! and how admins read them with the conversations they belong to (docs/contract/admin.md 5.11,
//! 5.12). `PgTraceStore` (`trace_pg.rs`) in production, `InMemoryTraceStore` in tests (injected
//! with `AppState::with_traces`). Every read here is for an admin: the handler has checked
//! `is_admin` before calling.

use std::{future::Future, pin::Pin, sync::Mutex};

use chrono::{DateTime, Duration, TimeZone, Utc};
use serde::Deserialize;
use uuid::Uuid;

use super::{
    conversations::{NewMessage, StoredMessage},
    trace::RunRecord,
};

/// admin.md 5.11: `limit` is 1–100, 50 when absent.
pub const LIST_DEFAULT: u32 = 50;
pub const LIST_MAX: u32 = 100;
/// admin.md 5.12: at most this many messages and runs of one conversation.
pub const MESSAGES_MAX: usize = 500;
pub const RUNS_MAX: usize = 200;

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
    pub runs: Vec<RunRecord>,
}

pub trait TraceStore: Send + Sync {
    /// Saves one run (section 4.10). The caller only logs a failure.
    fn record(&self, run: RunRecord) -> TraceFuture<'_, ()>;
    /// admin.md 5.11: every user's conversations, latest `updatedAt` first then by id, at most
    /// `limit`; with `id`, only the conversation with that id or with a run of that id.
    fn list(&self, limit: u32, id: Option<Uuid>) -> TraceFuture<'_, Vec<TracedConversation>>;
    /// admin.md 5.12.
    fn get(&self, id: Uuid) -> TraceFuture<'_, TracedConversationDetail>;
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
    runs: Vec<RunRecord>,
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

    pub fn with_run(self, run: RunRecord) -> Self {
        self.lock().runs.push(run);
        self
    }

    /// Every run recorded, in the order `record` saw them.
    pub fn runs(&self) -> Vec<RunRecord> {
        self.lock().runs.clone()
    }
}

impl TraceStore for InMemoryTraceStore {
    fn record(&self, run: RunRecord) -> TraceFuture<'_, ()> {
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
                .find(|r| r.run_id == id)
                .map_or(id, |r| r.conversation_id)
        });
        let mut out: Vec<TracedConversation> = inner
            .conversations
            .iter()
            .filter(|c| wanted.is_none_or(|w| w == c.id))
            .map(|c| {
                let runs: Vec<&RunRecord> = inner
                    .runs
                    .iter()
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
        let mut runs: Vec<RunRecord> = inner
            .runs
            .iter()
            .filter(|r| r.conversation_id == id)
            .cloned()
            .collect();
        runs.sort_by_key(|r| r.started_at);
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
}
