//! The queue between the logging layer and the database (admin.md 5.18). A `LogSink` never
//! waits: a full queue drops the line, which stays on stdout, and counts it. One `LogWriter` task
//! inserts the queued lines every second or every `BATCH_LINES`, and deletes lines past the
//! retention at most once an hour. Its own lines carry `logs::TARGET` and are never stored.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use chrono::{DateTime, TimeDelta, Utc};
use tokio::sync::mpsc::{self, error::TrySendError};

use super::{
    model::{RETENTION, StoredLine},
    store::LogStore,
};
use crate::weather::Clock;

/// Lines waiting for the writer; past it a line is dropped rather than wait or grow memory.
pub const QUEUE_LINES: usize = 10_000;
/// At most this many lines per insert.
pub const BATCH_LINES: usize = 200;
/// The longest a queued line waits before it is written.
pub const FLUSH_EVERY: Duration = Duration::from_secs(1);
/// Old lines are deleted at most this often.
pub const PRUNE_EVERY: TimeDelta = TimeDelta::hours(1);

/// The layer's end of the queue. Cloning shares it.
#[derive(Debug, Clone)]
pub struct LogSink {
    tx: mpsc::Sender<StoredLine>,
    dropped: Arc<AtomicU64>,
}

/// The writer's end of the queue.
#[derive(Debug)]
pub struct LogQueue {
    rx: mpsc::Receiver<StoredLine>,
    dropped: Arc<AtomicU64>,
}

/// A queue of `capacity` lines. Dropping the `LogQueue` (no database) turns the sink off.
pub fn channel(capacity: usize) -> (LogSink, LogQueue) {
    let (tx, rx) = mpsc::channel(capacity.max(1));
    let dropped = Arc::new(AtomicU64::new(0));
    (
        LogSink {
            tx,
            dropped: dropped.clone(),
        },
        LogQueue { rx, dropped },
    )
}

impl LogSink {
    /// Whether a writer still reads the queue: when not, the layer skips building the line.
    pub fn is_open(&self) -> bool {
        !self.tx.is_closed()
    }

    /// Queues `line` without waiting.
    pub fn send(&self, line: StoredLine) {
        if let Err(TrySendError::Full(_)) = self.tx.try_send(line) {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// The lines dropped so far because the queue was full.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

pub struct LogWriter {
    queue: LogQueue,
    store: Arc<dyn LogStore>,
    clock: Clock,
    pruned_at: Option<DateTime<Utc>>,
    dropped_reported: u64,
}

impl LogWriter {
    pub fn new(queue: LogQueue, store: Arc<dyn LogStore>, clock: Clock) -> Self {
        Self {
            queue,
            store,
            clock,
            pruned_at: None,
            dropped_reported: 0,
        }
    }

    /// Runs until every `LogSink` is gone, writing what is left before it returns.
    pub async fn run(mut self) {
        let mut tick = tokio::time::interval(FLUSH_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut batch = Vec::with_capacity(BATCH_LINES);
        loop {
            tokio::select! {
                line = self.queue.rx.recv() => match line {
                    Some(line) => {
                        batch.push(line);
                        if batch.len() >= BATCH_LINES {
                            self.write(&mut batch).await;
                        }
                    }
                    None => {
                        self.write(&mut batch).await;
                        return;
                    }
                },
                _ = tick.tick() => {
                    self.write(&mut batch).await;
                    self.prune().await;
                }
            }
        }
    }

    /// Writes every line queued now, without waiting for the next tick; how many.
    pub async fn drain(&mut self) -> usize {
        let mut written = 0;
        let mut batch = Vec::with_capacity(BATCH_LINES);
        while let Ok(line) = self.queue.rx.try_recv() {
            batch.push(line);
            if batch.len() >= BATCH_LINES {
                written += batch.len();
                self.write(&mut batch).await;
            }
        }
        written += batch.len();
        self.write(&mut batch).await;
        written
    }

    async fn write(&mut self, batch: &mut Vec<StoredLine>) {
        let dropped = self.queue.dropped.load(Ordering::Relaxed);
        if dropped > self.dropped_reported {
            tracing::warn!(
                dropped = dropped - self.dropped_reported,
                "the api_logs queue was full: these lines are only on stdout"
            );
            self.dropped_reported = dropped;
        }
        if batch.is_empty() {
            return;
        }
        let lines = std::mem::take(batch);
        let count = lines.len();
        if let Err(e) = self.store.insert(lines).await {
            tracing::warn!(error = ?e, lines = count, "storing api log lines failed: they are only on stdout");
        }
    }

    async fn prune(&mut self) {
        let now = (self.clock)();
        if self.pruned_at.is_some_and(|at| now - at < PRUNE_EVERY) {
            return;
        }
        self.pruned_at = Some(now);
        match self.store.delete_before(now - RETENTION).await {
            Ok(0) => {}
            Ok(deleted) => tracing::info!(deleted, "api log lines past their 14 days deleted"),
            Err(e) => tracing::warn!(error = ?e, "deleting old api log lines failed"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logs::store::InMemoryLogStore;
    use chrono::TimeZone;
    use serde_json::json;

    fn at(minutes: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 24, 9, 0, 0)
            .single()
            .unwrap_or_default()
            + TimeDelta::minutes(minutes)
    }

    fn line(time: DateTime<Utc>, message: &str) -> StoredLine {
        StoredLine {
            time,
            level: "INFO".into(),
            target: "atp_api::routes::sessions".into(),
            message: message.into(),
            ids: Vec::new(),
            line: json!({ "message": message }),
        }
    }

    #[tokio::test]
    async fn a_full_queue_drops_and_counts_instead_of_waiting() {
        let (sink, queue) = channel(2);
        for i in 0..5 {
            sink.send(line(at(i), "x"));
        }
        assert_eq!(sink.dropped(), 3);
        let store = Arc::new(InMemoryLogStore::default());
        let mut writer = LogWriter::new(queue, store.clone(), Arc::new(|| at(0)));
        assert_eq!(writer.drain().await, 2);
        assert_eq!(store.lines().len(), 2);
    }

    #[tokio::test]
    async fn the_writer_writes_what_is_left_when_the_sinks_are_gone() {
        let (sink, queue) = channel(QUEUE_LINES);
        for i in 0..(BATCH_LINES + 5) {
            sink.send(line(at(0), &format!("line {i}")));
        }
        drop(sink);
        let store = Arc::new(InMemoryLogStore::default());
        LogWriter::new(queue, store.clone(), Arc::new(|| at(0)))
            .run()
            .await;
        let lines = store.lines();
        assert_eq!(lines.len(), BATCH_LINES + 5);
        assert_eq!(lines[0].message, "line 0");
    }

    #[tokio::test]
    async fn lines_past_the_retention_are_deleted_at_most_once_an_hour() {
        let (_sink, queue) = channel(4);
        let store = Arc::new(InMemoryLogStore::default());
        let old = at(0) - RETENTION - TimeDelta::minutes(1);
        store
            .insert(vec![line(old, "old"), line(at(0), "new")])
            .await
            .ok();
        let mut writer = LogWriter::new(queue, store.clone(), Arc::new(|| at(0)));
        writer.prune().await;
        assert_eq!(store.lines().len(), 1);
        store.insert(vec![line(old, "old again")]).await.ok();
        writer.prune().await;
        assert_eq!(store.lines().len(), 2, "within the hour nothing is deleted");
    }
}
