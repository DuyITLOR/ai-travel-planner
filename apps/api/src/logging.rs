//! The api's log lines (docs/contract/agent.md section 4.10, "Định dạng log của api" and "Log của
//! lượt"). `JsonLayer` writes every event to stdout as one JSON object with `service` and, inside
//! an `agent_turn` span, the turn's `run_id`, `conversation_id` and `turn`. `RunLogLayer` keeps the
//! events written inside an `agent_turn` span in a bounded buffer per run (`RunLogs`), which the
//! route takes when it saves the turn's trace. `StoredLogLayer` queues every `INFO`-or-above
//! line, in a turn or not, for `api_logs` (agent.md 4.10 "Dòng log được lưu", admin.md 5.18).
//! All are plain `tracing_subscriber` layers.
//!
//! No layer logs, waits or panics: a poisoned buffer is recovered, a full queue drops the line.

use std::{
    collections::HashMap,
    fmt,
    io::Write,
    sync::{Arc, Mutex, MutexGuard},
};

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use tracing::{
    Event, Level, Subscriber,
    field::{Field, Visit},
    span,
};
use tracing_subscriber::{Layer, fmt::MakeWriter, layer::Context, registry::LookupSpan};
use uuid::Uuid;

use crate::logs::{
    self,
    model::{StoredLine, collect_ids},
    writer::LogSink,
};

/// Section 4.10: the `service` of every JSON line.
pub const SERVICE: &str = "atp-api";
/// Section 4.10: the span every log line of a background turn is written in.
pub const TURN_SPAN: &str = "agent_turn";
/// Section 4.10 `logs`: at most this many lines per run, the later ones are dropped.
pub const RUN_LOG_LINES_MAX: usize = 200;
/// Section 4.10 `logs`: each `message` and each value of `fields` is cut to 2 KiB.
pub const RUN_LOG_VALUE_MAX: usize = 2048;

/// One log line of a run, as `agent_runs.logs` stores it and admin.md 5.14 shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogLine {
    pub time: String,
    pub level: String,
    pub target: String,
    pub message: String,
    #[serde(default)]
    pub fields: Map<String, Value>,
}

/// `LOG_FORMAT`: JSON lines (the default) or `fmt`'s human text for local runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Json,
    Text,
}

/// The fields of an event or a span, `message` apart.
#[derive(Default)]
struct Fields {
    message: Option<String>,
    fields: Map<String, Value>,
}

impl Fields {
    fn put(&mut self, field: &Field, value: Value) {
        if field.name() == "message" {
            self.message = Some(match value {
                Value::String(s) => s,
                other => other.to_string(),
            });
        } else {
            self.fields.insert(field.name().to_string(), value);
        }
    }
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.put(field, Value::String(value.to_string()));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.put(field, Value::Bool(value));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.put(field, Value::from(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.put(field, Value::from(value));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        let value =
            Number::from_f64(value).map_or_else(|| Value::String(value.to_string()), Value::Number);
        self.put(field, value);
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.put(field, Value::String(format!("{value:?}")));
    }
}

/// The ids of a turn, kept on its `agent_turn` span.
#[derive(Debug, Clone)]
struct TurnIds {
    run_id: String,
    conversation_id: Option<String>,
    turn: Option<String>,
}

/// Keeps the ids of an `agent_turn` span on it, once, whichever layer sees it first.
fn remember_turn<S>(attrs: &span::Attributes<'_>, id: &span::Id, ctx: &Context<'_, S>)
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    if attrs.metadata().name() != TURN_SPAN {
        return;
    }
    let Some(span) = ctx.span(id) else {
        return;
    };
    let mut extensions = span.extensions_mut();
    if extensions.get_mut::<TurnIds>().is_some() {
        return;
    }
    let mut fields = Fields::default();
    attrs.record(&mut fields);
    let text = |key: &str| {
        fields
            .fields
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let Some(run_id) = text("run_id") else {
        return;
    };
    extensions.insert(TurnIds {
        run_id,
        conversation_id: text("conversation_id"),
        turn: text("turn"),
    });
}

/// The ids of the `agent_turn` span an event is written in, if any.
fn turn_of<S>(ctx: &Context<'_, S>, event: &Event<'_>) -> Option<TurnIds>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    ctx.event_scope(event)?
        .find_map(|span| span.extensions().get::<TurnIds>().cloned())
}

fn run_of_span<S>(id: &span::Id, ctx: &Context<'_, S>) -> Option<Uuid>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    let span = ctx.span(id)?;
    let extensions = span.extensions();
    let ids = extensions.get::<TurnIds>()?;
    Uuid::parse_str(&ids.run_id).ok()
}

/// The line of an event, its fields as they were logged.
fn line_of(event: &Event<'_>) -> LogLine {
    line_at(event, Utc::now())
}

/// The line of an event logged at `at`.
fn line_at(event: &Event<'_>, at: DateTime<Utc>) -> LogLine {
    let mut fields = Fields::default();
    event.record(&mut fields);
    let meta = event.metadata();
    LogLine {
        time: at.to_rfc3339_opts(SecondsFormat::Micros, true),
        level: meta.level().as_str().to_string(),
        target: meta.target().to_string(),
        message: fields.message.unwrap_or_default(),
        fields: fields.fields,
    }
}

/// Cuts `s` to at most `max` bytes, on a character boundary.
fn cut(s: &mut String, max: usize) {
    if s.len() <= max {
        return;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s.truncate(end);
}

/// Section 4.10 `logs`: the message and every value cut to 2 KiB.
fn bounded(mut line: LogLine) -> LogLine {
    cut(&mut line.message, RUN_LOG_VALUE_MAX);
    for value in line.fields.values_mut() {
        match value {
            Value::String(s) => cut(s, RUN_LOG_VALUE_MAX),
            Value::Number(_) | Value::Bool(_) | Value::Null => {}
            other => {
                let mut text = other.to_string();
                cut(&mut text, RUN_LOG_VALUE_MAX);
                *other = Value::String(text);
            }
        }
    }
    line
}

/// Writes each event as one JSON line (section 4.10 "Định dạng log của api").
pub struct JsonLayer<W> {
    make_writer: W,
}

impl<W> JsonLayer<W> {
    pub fn new(make_writer: W) -> Self {
        Self { make_writer }
    }
}

/// One JSON object: `time`, `level`, `service`, `target`, `message`, `fields`, and the turn's ids
/// when the event is inside an `agent_turn` span.
fn json_line(line: LogLine, turn: Option<TurnIds>) -> String {
    let mut text = Value::Object(json_object(line, turn)).to_string();
    text.push('\n');
    text
}

fn json_object(line: LogLine, turn: Option<TurnIds>) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("time".into(), Value::String(line.time));
    out.insert("level".into(), Value::String(line.level));
    out.insert("service".into(), Value::String(SERVICE.into()));
    out.insert("target".into(), Value::String(line.target));
    out.insert("message".into(), Value::String(line.message));
    out.insert("fields".into(), Value::Object(line.fields));
    if let Some(ids) = turn {
        out.insert("run_id".into(), Value::String(ids.run_id));
        if let Some(c) = ids.conversation_id {
            out.insert("conversation_id".into(), Value::String(c));
        }
        if let Some(t) = ids.turn {
            out.insert("turn".into(), Value::String(t));
        }
    }
    out
}

impl<S, W> Layer<S> for JsonLayer<W>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    W: for<'w> MakeWriter<'w> + 'static,
{
    fn on_new_span(&self, attrs: &span::Attributes<'_>, id: &span::Id, ctx: Context<'_, S>) {
        remember_turn(attrs, id, &ctx);
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let text = json_line(line_of(event), turn_of(&ctx, event));
        let mut writer = self.make_writer.make_writer_for(event.metadata());
        // Nowhere to report a failed write of a log line.
        let _ = writer.write_all(text.as_bytes());
    }
}

/// The log lines of the runs going on now, by run id. `RunLogLayer` fills it, the route takes a
/// run's lines when it saves the trace. Cloning shares it.
#[derive(Debug, Clone, Default)]
pub struct RunLogs {
    inner: Arc<Mutex<HashMap<Uuid, Vec<LogLine>>>>,
}

impl RunLogs {
    fn lock(&self) -> MutexGuard<'_, HashMap<Uuid, Vec<LogLine>>> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn open(&self, run: Uuid) {
        self.lock().entry(run).or_default();
    }

    fn push(&self, run: Uuid, line: LogLine) {
        if let Some(lines) = self.lock().get_mut(&run)
            && lines.len() < RUN_LOG_LINES_MAX
        {
            lines.push(line);
        }
    }

    fn close(&self, run: Uuid) {
        self.lock().remove(&run);
    }

    /// The lines of `run` so far, in order; later lines of the run are no longer kept.
    pub fn take(&self, run: Uuid) -> Vec<LogLine> {
        self.lock().remove(&run).unwrap_or_default()
    }
}

/// Captures the events inside each `agent_turn` span into `RunLogs` (section 4.10 `logs`).
pub struct RunLogLayer {
    logs: RunLogs,
}

impl RunLogLayer {
    pub fn new(logs: RunLogs) -> Self {
        Self { logs }
    }
}

impl<S> Layer<S> for RunLogLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &span::Attributes<'_>, id: &span::Id, ctx: Context<'_, S>) {
        remember_turn(attrs, id, &ctx);
        if let Some(run) = run_of_span(id, &ctx) {
            self.logs.open(run);
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let Some(run) = turn_of(&ctx, event).and_then(|ids| Uuid::parse_str(&ids.run_id).ok())
        else {
            return;
        };
        self.logs.push(run, bounded(line_of(event)));
    }

    fn on_close(&self, id: span::Id, ctx: Context<'_, S>) {
        if let Some(run) = run_of_span(&id, &ctx) {
            self.logs.close(run);
        }
    }
}

/// Targets whose lines are never stored: the writer of `api_logs` and the database driver, so
/// that storing a line never logs a line to store.
const UNSTORED_TARGETS: [&str; 2] = [logs::TARGET, "sqlx"];

fn is_stored_target(target: &str) -> bool {
    !UNSTORED_TARGETS.iter().any(|t| {
        target == *t
            || target
                .strip_prefix(t)
                .is_some_and(|rest| rest.starts_with("::"))
    })
}

/// A stored line (admin.md 5.18): the stdout object, values cut to 2 KiB, with the UUIDs of the
/// turn, the message and the fields.
fn stored_line(line: LogLine, turn: Option<TurnIds>, at: DateTime<Utc>) -> StoredLine {
    let mut ids = Vec::new();
    if let Some(t) = &turn {
        collect_ids(&t.run_id, &mut ids);
        if let Some(c) = &t.conversation_id {
            collect_ids(c, &mut ids);
        }
    }
    collect_ids(&line.message, &mut ids);
    for value in line.fields.values() {
        if let Value::String(s) = value {
            collect_ids(s, &mut ids);
        }
    }
    StoredLine {
        time: at,
        level: line.level.clone(),
        target: line.target.clone(),
        message: line.message.clone(),
        ids,
        line: Value::Object(json_object(line, turn)),
    }
}

/// Queues every `INFO`-or-above event for `api_logs` (agent.md 4.10 "Dòng log được lưu"),
/// without waiting: the `LogWriter` task does the inserts.
pub struct StoredLogLayer {
    sink: LogSink,
}

impl StoredLogLayer {
    pub fn new(sink: LogSink) -> Self {
        Self { sink }
    }
}

impl<S> Layer<S> for StoredLogLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &span::Attributes<'_>, id: &span::Id, ctx: Context<'_, S>) {
        remember_turn(attrs, id, &ctx);
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let meta = event.metadata();
        if *meta.level() > Level::INFO || !is_stored_target(meta.target()) || !self.sink.is_open() {
            return;
        }
        let at = Utc::now();
        let line = bounded(line_at(event, at));
        self.sink.send(stored_line(line, turn_of(&ctx, event), at));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::layer::SubscriberExt;

    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);

    impl Write for Captured {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn lines(c: &Captured) -> Vec<Value> {
        String::from_utf8_lossy(&c.0.lock().unwrap_or_else(|e| e.into_inner()))
            .lines()
            .map(|l| serde_json::from_str(l).expect("each line is one JSON object"))
            .collect()
    }

    const RUN: Uuid = Uuid::from_u128(0x0c7e_5a1d_8f2b_4e6a_b3c9_71d4_e2f8_a650);
    const CONVERSATION: Uuid = Uuid::from_u128(0x5b1f_8f0e_2c6a_4d7e_9a43_0f6c_2d1e_8b77);

    #[test]
    fn the_json_layer_writes_one_object_per_line_with_the_service_and_the_turn() {
        let captured = Captured::default();
        let writer = captured.clone();
        let subscriber =
            tracing_subscriber::registry().with(JsonLayer::new(move || writer.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(port = 4000, "outside a turn");
            let span = tracing::info_span!(
                "agent_turn",
                run_id = %RUN,
                conversation_id = %CONVERSATION,
                turn = "schedule"
            );
            let _entered = span.enter();
            tracing::warn!(elapsed_ms = 12u64, outcome = "complete", "agent run");
        });
        let lines = lines(&captured);
        assert_eq!(lines.len(), 2, "{lines:?}");
        for line in &lines {
            assert_eq!(line["service"], SERVICE);
            assert!(line["time"].as_str().is_some_and(|t| t.ends_with('Z')));
            assert_eq!(line["target"], module_path!());
        }
        assert_eq!(lines[0]["level"], "INFO");
        assert_eq!(lines[0]["message"], "outside a turn");
        assert_eq!(lines[0]["fields"]["port"], 4000);
        assert!(lines[0].get("run_id").is_none());
        assert_eq!(lines[1]["level"], "WARN");
        assert_eq!(lines[1]["message"], "agent run");
        assert_eq!(lines[1]["fields"]["outcome"], "complete");
        assert_eq!(lines[1]["run_id"], RUN.to_string());
        assert_eq!(lines[1]["conversation_id"], CONVERSATION.to_string());
        assert_eq!(lines[1]["turn"], "schedule");
    }

    #[test]
    fn a_run_keeps_its_own_lines_bounded_and_cut() {
        let logs = RunLogs::default();
        let subscriber = tracing_subscriber::registry().with(RunLogLayer::new(logs.clone()));
        let other = Uuid::from_u128(7);
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!("before any turn");
            let span = tracing::info_span!("agent_turn", run_id = %RUN, turn = "suggest");
            let other_span = tracing::info_span!("agent_turn", run_id = %other, turn = "suggest");
            {
                let _entered = other_span.enter();
                tracing::info!("the other run");
            }
            let _entered = span.enter();
            tracing::info!(note = "é".repeat(RUN_LOG_VALUE_MAX), "first");
            for i in 0..RUN_LOG_LINES_MAX + 5 {
                tracing::info!(i, "more");
            }
            let taken = logs.take(RUN);
            assert_eq!(taken.len(), RUN_LOG_LINES_MAX);
            assert_eq!(taken[0].message, "first");
            let note = taken[0].fields["note"].as_str().unwrap_or_default();
            assert!(note.len() <= RUN_LOG_VALUE_MAX && note.len() >= RUN_LOG_VALUE_MAX - 1);
            tracing::info!("after the trace was saved");
            assert!(logs.take(RUN).is_empty(), "a taken run keeps nothing more");
            assert_eq!(logs.take(other).len(), 1);
        });
    }

    #[tokio::test]
    async fn the_stored_layer_keeps_the_ids_of_fields_and_turn_and_skips_its_own_lines() {
        use crate::logs::{
            store::InMemoryLogStore,
            writer::{LogWriter, channel},
        };
        let (sink, queue) = channel(64);
        let session = Uuid::from_u128(0x9a7b_3c2d_4e5f_4a6b_8c7d_0e1f_2a3b_4c5d);
        let itinerary = Uuid::from_u128(0x0b6f_8a4e_1c2d_4e5f_8a9b_0c1d_2e3f_4a5b);
        let subscriber = tracing_subscriber::registry().with(StoredLogLayer::new(sink.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(session_id = %session, linked = ?Some(itinerary), "plan session saved");
            tracing::debug!(session_id = %session, "below INFO");
            tracing::warn!(target: "atp_api::logs::writer", session_id = %session, "own line");
            tracing::warn!(target: "atp_api::logs", session_id = %session, "own line");
            tracing::warn!(target: "sqlx::query", session_id = %session, "driver line");
            let span = tracing::info_span!(
                "agent_turn",
                run_id = %RUN,
                conversation_id = %CONVERSATION,
                turn = "schedule"
            );
            span.in_scope(|| tracing::warn!(note = "é".repeat(RUN_LOG_VALUE_MAX), "agent run"));
        });
        let store = Arc::new(InMemoryLogStore::default());
        let mut writer = LogWriter::new(
            queue,
            store.clone(),
            Arc::new(|| chrono::DateTime::<Utc>::UNIX_EPOCH),
        );
        writer.drain().await;
        let lines = store.lines();
        let messages: Vec<&str> = lines.iter().map(|l| l.message.as_str()).collect();
        assert_eq!(messages, ["plan session saved", "agent run"]);

        let mut ids = lines[0].ids.clone();
        ids.sort();
        let mut expected = [session, itinerary];
        expected.sort();
        assert_eq!(ids, expected);
        assert_eq!(lines[0].level, "INFO");
        assert_eq!(lines[0].line["service"], SERVICE);
        assert_eq!(lines[0].line["fields"]["session_id"], session.to_string());
        assert!(lines[0].line.get("run_id").is_none());

        assert_eq!(lines[1].ids, [RUN, CONVERSATION]);
        assert_eq!(lines[1].line["run_id"], RUN.to_string());
        assert_eq!(lines[1].line["turn"], "schedule");
        let note = lines[1].line["fields"]["note"].as_str().unwrap_or_default();
        assert!(note.len() <= RUN_LOG_VALUE_MAX, "values are cut to 2 KiB");
        assert_eq!(sink.dropped(), 0);
    }

    #[test]
    fn without_a_writer_the_stored_layer_does_nothing() {
        let (sink, queue) = crate::logs::writer::channel(4);
        drop(queue);
        let subscriber = tracing_subscriber::registry().with(StoredLogLayer::new(sink.clone()));
        tracing::subscriber::with_default(subscriber, || tracing::info!("no database"));
        assert!(!sink.is_open());
        assert_eq!(sink.dropped(), 0);
    }

    #[test]
    fn a_closed_turn_leaves_nothing_behind() {
        let logs = RunLogs::default();
        let subscriber = tracing_subscriber::registry().with(RunLogLayer::new(logs.clone()));
        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!("agent_turn", run_id = %RUN);
            span.in_scope(|| tracing::info!("inside"));
            drop(span);
        });
        assert!(logs.lock().is_empty());
    }
}
