//! Where the stored log lines live (admin.md 5.18, table `api_logs`). `PgLogStore` (`pg.rs`) in
//! production, `InMemoryLogStore` in tests (injected with `AppState::with_logs`). Reads are for
//! an admin: the handler has checked `is_admin` before calling.

use std::{
    future::Future,
    pin::Pin,
    sync::{Mutex, MutexGuard},
};

use chrono::{DateTime, Utc};

use super::model::{LogQuery, StoredLine};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogError {
    /// No database configured, or it cannot be reached.
    Unavailable,
    Internal(String),
}

pub type LogResult<T> = Result<T, LogError>;
pub type LogFuture<'a, T> = Pin<Box<dyn Future<Output = LogResult<T>> + Send + 'a>>;

pub trait LogStore: Send + Sync {
    /// Saves `lines` in one statement. The writer only logs a failure.
    fn insert(&self, lines: Vec<StoredLine>) -> LogFuture<'_, ()>;
    /// admin.md 5.18: the lines `query` matches, newest `time` first, at most `query.limit`.
    fn search(&self, query: LogQuery) -> LogFuture<'_, Vec<StoredLine>>;
    /// Deletes the lines older than `before`; how many.
    fn delete_before(&self, before: DateTime<Utc>) -> LogFuture<'_, u64>;
}

/// Lines kept in memory, in the order they were inserted, for tests.
#[derive(Default)]
pub struct InMemoryLogStore {
    lines: Mutex<Vec<StoredLine>>,
}

fn ready<'a, T: Send + 'a>(r: LogResult<T>) -> LogFuture<'a, T> {
    Box::pin(std::future::ready(r))
}

impl InMemoryLogStore {
    fn lock(&self) -> MutexGuard<'_, Vec<StoredLine>> {
        self.lines.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Every line stored so far, oldest insert first.
    pub fn lines(&self) -> Vec<StoredLine> {
        self.lock().clone()
    }
}

impl LogStore for InMemoryLogStore {
    fn insert(&self, lines: Vec<StoredLine>) -> LogFuture<'_, ()> {
        self.lock().extend(lines);
        ready(Ok(()))
    }

    fn search(&self, query: LogQuery) -> LogFuture<'_, Vec<StoredLine>> {
        let lines = self.lock();
        let mut found: Vec<(usize, &StoredLine)> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| query.matches(l))
            .collect();
        found.sort_by(|(i, a), (j, b)| b.time.cmp(&a.time).then(j.cmp(i)));
        let out = found
            .into_iter()
            .take(query.limit)
            .map(|(_, l)| l.clone())
            .collect();
        ready(Ok(out))
    }

    fn delete_before(&self, before: DateTime<Utc>) -> LogFuture<'_, u64> {
        let mut lines = self.lock();
        let was = lines.len();
        lines.retain(|l| l.time >= before);
        let gone = u64::try_from(was - lines.len()).unwrap_or(u64::MAX);
        ready(Ok(gone))
    }
}
