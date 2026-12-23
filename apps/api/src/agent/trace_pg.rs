//! The traces of agent turns in Supabase Postgres (`supabase/migrations/*_create_agent_runs.sql`,
//! `*_agent_runs_logs_and_alerts.sql`), the admin's read of every user's agent conversations
//! (docs/contract/admin.md 5.11, 5.12), the dashboard's runs (5.13) and the SLO's alerts (5.14).
//!
//! Everything runs as the pool's role, the tables' owner: `agent_runs` has RLS on and no policy,
//! so nobody else reads or writes it, and an admin's read of other users' conversations is what
//! 5.11 and 5.12 are for (the handler checked `is_admin` first).

use chrono::{DateTime, SecondsFormat, Utc};
use serde::de::DeserializeOwned;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    conversations::StoredMessage,
    trace::TracedRun,
    trace_store::{
        AlertRecord, MESSAGES_MAX, NewAlert, RUNS_MAX, RunStat, TraceError, TraceFuture,
        TraceResult, TraceStore, TracedConversation, TracedConversationDetail, WINDOW_RUNS_MAX,
    },
};
use crate::db::Db;

pub struct PgTraceStore {
    db: Db,
}

impl PgTraceStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn begin(&self) -> TraceResult<Transaction<'static, Postgres>> {
        let pool = self.db.pool().ok_or(TraceError::Unavailable)?;
        pool.begin().await.map_err(db_error)
    }
}

/// Connection trouble is 503; anything else is a bug.
fn db_error(err: sqlx::Error) -> TraceError {
    match err {
        sqlx::Error::PoolTimedOut
        | sqlx::Error::PoolClosed
        | sqlx::Error::Io(_)
        | sqlx::Error::Tls(_) => {
            tracing::error!(%err, "database unreachable");
            TraceError::Unavailable
        }
        other => TraceError::Internal(other.to_string()),
    }
}

fn parse<T: DeserializeOwned>(text: &str) -> TraceResult<T> {
    serde_json::from_str(text).map_err(|e| TraceError::Internal(format!("decoding a row: {e}")))
}

/// The integer columns of `agent_runs` hold at most `i32::MAX`.
fn int(n: u64) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

// Values reach the SQL only through `.bind()`; the statements are fixed literals.

/// `$1` run id, `$2` conversation, `$3` message id or null, `$4` caller, `$5` turn, `$6` start
/// (RFC 3339), `$7`–`$12` elapsed ms and the counts, `$13` outcome, `$14` model or null,
/// `$15` steps as JSON text, `$16` plan or null, `$17` limit or null, `$18` logs as JSON text.
const INSERT_SQL: &str = "insert into public.agent_runs
       (id, conversation_id, message_id, user_id, turn, started_at, elapsed_ms, tool_calls,
        model_calls, repair_rounds, prompt_tokens, completion_tokens, outcome, model, steps,
        plan_seq, limit_hit, logs)
     values ($1::uuid, $2::uuid, $3, $4::uuid, $5, $6::timestamptz, $7, $8, $9, $10, $11, $12,
             $13, $14, $15::jsonb, $16, $17, $18::jsonb)";

/// `$1` limit, `$2` a conversation id or a run id, or null for every conversation.
const LIST_SQL: &str = r#"select coalesce(json_agg(json_build_object(
       'id', c.id, 'title', c.title, 'user_id', c.user_id, 'owner_name', p.display_name,
       'created_at', to_char(c.created_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
       'updated_at', to_char(c.updated_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
       'message_count', (select count(*) from public.agent_messages m
                          where m.conversation_id = c.id),
       'run_count', (select count(*) from public.agent_runs r where r.conversation_id = c.id),
       'last_outcome', (select r.outcome from public.agent_runs r
                         where r.conversation_id = c.id
                         order by r.started_at desc, r.id desc limit 1))
       order by c.updated_at desc, c.id), '[]'::json)::text
     from (select * from public.agent_conversations a
           where $2::uuid is null
              or a.id = $2::uuid
              or exists (select 1 from public.agent_runs r
                          where r.id = $2::uuid and r.conversation_id = a.id)
           order by a.updated_at desc, a.id
           limit $1) c
     left join public.profiles p on p.id = c.user_id"#;

/// `$1` conversation id.
const HEADER_SQL: &str = r#"select json_build_object(
       'id', c.id, 'title', c.title, 'user_id', c.user_id, 'owner_name', p.display_name,
       'created_at', to_char(c.created_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
       'updated_at', to_char(c.updated_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
       'message_count', 0, 'run_count', 0, 'last_outcome', null)::text
     from public.agent_conversations c
     left join public.profiles p on p.id = c.user_id
     where c.id = $1::uuid"#;

/// `$1` conversation id, `$2` at most this many messages.
const MESSAGES_SQL: &str = r#"select coalesce(json_agg(json_build_object(
       'id', m.id, 'role', m.role, 'kind', m.kind, 'text', m.text, 'payload', m.payload,
       'context_tokens', m.context_tokens,
       'created_at', to_char(m.created_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'))
       order by m.id), '[]'::json)::text
     from (select * from public.agent_messages
           where conversation_id = $1::uuid
           order by id
           limit $2) m"#;

/// `$1` conversation id, `$2` at most this many runs.
const RUNS_SQL: &str = r#"select coalesce(json_agg(json_build_object(
       'run_id', r.id, 'conversation_id', r.conversation_id, 'user_id', r.user_id,
       'turn', r.turn, 'message_id', r.message_id,
       'started_at', to_char(r.started_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
       'elapsed_ms', r.elapsed_ms, 'outcome', r.outcome, 'model', r.model,
       'tool_calls', r.tool_calls, 'model_calls', r.model_calls,
       'repair_rounds', r.repair_rounds, 'prompt_tokens', r.prompt_tokens,
       'completion_tokens', r.completion_tokens, 'steps', r.steps,
       'plan_seq', r.plan_seq, 'limit_hit', r.limit_hit, 'logs', r.logs)
       order by r.started_at, r.id), '[]'::json)::text
     from (select * from public.agent_runs
           where conversation_id = $1::uuid
           order by started_at, id
           limit $2) r"#;

/// `$1` from, `$2` to (RFC 3339, both included), `$3` at most this many runs.
const WINDOW_SQL: &str = r#"select coalesce(json_agg(json_build_object(
       'conversation_id', r.conversation_id, 'turn', r.turn,
       'started_at', to_char(r.started_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
       'elapsed_ms', r.elapsed_ms, 'outcome', r.outcome, 'limit_hit', r.limit_hit,
       'plan_seq', r.plan_seq, 'prompt_tokens', r.prompt_tokens,
       'completion_tokens', r.completion_tokens, 'repair_rounds', r.repair_rounds,
       'steps', r.steps)
       order by r.started_at, r.id), '[]'::json)::text
     from (select * from public.agent_runs
           where started_at >= $1::timestamptz and started_at <= $2::timestamptz
           order by started_at, id
           limit $3) r"#;

/// `$1` from, `$2` to (RFC 3339, both included).
const TOKENS_SQL: &str = "select coalesce(sum(prompt_tokens), 0)::bigint,
            coalesce(sum(completion_tokens), 0)::bigint
     from public.agent_runs
     where started_at >= $1::timestamptz and started_at <= $2::timestamptz";

/// `$1` from, `$2` to (RFC 3339, both included).
const DURATIONS_SQL: &str = "select coalesce(json_agg(elapsed_ms), '[]'::json)::text
     from public.agent_runs
     where started_at >= $1::timestamptz and started_at <= $2::timestamptz";

/// `$1` rule, `$2` fired at, `$3` percent, `$4` target, `$5` seconds, `$6` minutes, `$7` turns,
/// `$8` run id. The partial unique index keeps one open alert per rule: a second insert while
/// one is open adds nothing and returns no row.
const FIRE_SQL: &str = "insert into public.agent_alerts
       (rule, fired_at, value_percent, target_percent, turn_seconds, window_minutes,
        turns_in_window, run_id)
     values ($1, $2::timestamptz, $3, $4, $5, $6, $7, $8::uuid)
     on conflict (rule) where resolved_at is null do nothing
     returning id::text";

/// `$1` rule, `$2` when (RFC 3339).
const RESOLVE_SQL: &str = "update public.agent_alerts
     set resolved_at = greatest($2::timestamptz, fired_at)
     where rule = $1 and resolved_at is null";

/// `$1` alert id.
const NOTIFIED_SQL: &str = "update public.agent_alerts set notified = true where id = $1::uuid";

/// `$1` at most this many alerts.
const ALERTS_SQL: &str = r#"select coalesce(json_agg(json_build_object(
       'id', a.id, 'rule', a.rule,
       'fired_at', to_char(a.fired_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
       'resolved_at', case when a.resolved_at is null then null else
         to_char(a.resolved_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') end,
       'value_percent', a.value_percent, 'target_percent', a.target_percent,
       'turn_seconds', a.turn_seconds, 'window_minutes', a.window_minutes,
       'turns_in_window', a.turns_in_window, 'run_id', a.run_id, 'notified', a.notified)
       order by a.fired_at desc, a.id), '[]'::json)::text
     from (select * from public.agent_alerts
           order by fired_at desc, id
           limit $1) a"#;

fn instant(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Micros, true)
}

fn non_negative(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

fn limit_of(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

impl TraceStore for PgTraceStore {
    fn record(&self, traced: TracedRun) -> TraceFuture<'_, ()> {
        Box::pin(async move {
            let TracedRun {
                record: run,
                plan_seq,
                limit_hit,
                logs,
            } = traced;
            let steps = serde_json::to_string(&run.steps)
                .map_err(|e| TraceError::Internal(format!("encoding the steps: {e}")))?;
            let logs = serde_json::to_string(&logs)
                .map_err(|e| TraceError::Internal(format!("encoding the logs: {e}")))?;
            let pool = self.db.pool().ok_or(TraceError::Unavailable)?;
            sqlx::query(INSERT_SQL)
                .bind(run.run_id.to_string())
                .bind(run.conversation_id.to_string())
                .bind(run.message_id)
                .bind(run.user_id.to_string())
                .bind(run.turn.as_str())
                .bind(instant(run.started_at))
                .bind(int(run.elapsed_ms))
                .bind(int(run.tool_calls))
                .bind(int(run.model_calls))
                .bind(int(run.repair_rounds))
                .bind(int(run.prompt_tokens))
                .bind(int(run.completion_tokens))
                .bind(&run.outcome)
                .bind(&run.model)
                .bind(steps)
                .bind(plan_seq.map(|p| int(u64::from(p))))
                .bind(limit_hit)
                .bind(logs)
                .execute(pool)
                .await
                .map_err(db_error)?;
            Ok(())
        })
    }

    fn list(&self, limit: u32, id: Option<Uuid>) -> TraceFuture<'_, Vec<TracedConversation>> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(TraceError::Unavailable)?;
            let text: String = sqlx::query_scalar(LIST_SQL)
                .bind(i64::from(limit))
                .bind(id.map(|id| id.to_string()))
                .fetch_one(pool)
                .await
                .map_err(db_error)?;
            parse(&text)
        })
    }

    fn get(&self, id: Uuid) -> TraceFuture<'_, TracedConversationDetail> {
        Box::pin(async move {
            let mut tx = self.begin().await?;
            let header: Option<String> = sqlx::query_scalar(HEADER_SQL)
                .bind(id.to_string())
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
            let Some(header) = header else {
                return Err(TraceError::NotFound);
            };
            let messages: String = sqlx::query_scalar(MESSAGES_SQL)
                .bind(id.to_string())
                .bind(limit_of(MESSAGES_MAX))
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            let runs: String = sqlx::query_scalar(RUNS_SQL)
                .bind(id.to_string())
                .bind(limit_of(RUNS_MAX))
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            let c: TracedConversation = parse(&header)?;
            let messages: Vec<StoredMessage> = parse(&messages)?;
            let runs: Vec<TracedRun> = parse(&runs)?;
            Ok(TracedConversationDetail {
                id: c.id,
                title: c.title,
                user_id: c.user_id,
                owner_name: c.owner_name,
                created_at: c.created_at,
                updated_at: c.updated_at,
                messages,
                runs,
            })
        })
    }

    fn window(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> TraceFuture<'_, Vec<RunStat>> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(TraceError::Unavailable)?;
            let text: String = sqlx::query_scalar(WINDOW_SQL)
                .bind(instant(from))
                .bind(instant(to))
                .bind(limit_of(WINDOW_RUNS_MAX))
                .fetch_one(pool)
                .await
                .map_err(db_error)?;
            parse(&text)
        })
    }

    fn tokens(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> TraceFuture<'_, (u64, u64)> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(TraceError::Unavailable)?;
            let (prompt, completion): (i64, i64) = sqlx::query_as(TOKENS_SQL)
                .bind(instant(from))
                .bind(instant(to))
                .fetch_one(pool)
                .await
                .map_err(db_error)?;
            Ok((non_negative(prompt), non_negative(completion)))
        })
    }

    fn durations(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> TraceFuture<'_, Vec<u64>> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(TraceError::Unavailable)?;
            let text: String = sqlx::query_scalar(DURATIONS_SQL)
                .bind(instant(from))
                .bind(instant(to))
                .fetch_one(pool)
                .await
                .map_err(db_error)?;
            parse(&text)
        })
    }

    fn fire_alert(&self, alert: NewAlert) -> TraceFuture<'_, Option<Uuid>> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(TraceError::Unavailable)?;
            let id: Option<String> = sqlx::query_scalar(FIRE_SQL)
                .bind(&alert.rule)
                .bind(instant(alert.fired_at))
                .bind(alert.value_percent)
                .bind(int(u64::from(alert.target_percent)))
                .bind(int(u64::from(alert.turn_seconds)))
                .bind(int(u64::from(alert.window_minutes)))
                .bind(int(alert.turns_in_window))
                .bind(alert.run_id.to_string())
                .fetch_optional(pool)
                .await
                .map_err(db_error)?;
            id.map(|id| {
                Uuid::parse_str(&id)
                    .map_err(|e| TraceError::Internal(format!("decoding an alert id: {e}")))
            })
            .transpose()
        })
    }

    fn resolve_alert(&self, rule: String, at: DateTime<Utc>) -> TraceFuture<'_, bool> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(TraceError::Unavailable)?;
            let done = sqlx::query(RESOLVE_SQL)
                .bind(rule)
                .bind(instant(at))
                .execute(pool)
                .await
                .map_err(db_error)?;
            Ok(done.rows_affected() > 0)
        })
    }

    fn mark_notified(&self, id: Uuid) -> TraceFuture<'_, ()> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(TraceError::Unavailable)?;
            sqlx::query(NOTIFIED_SQL)
                .bind(id.to_string())
                .execute(pool)
                .await
                .map_err(db_error)?;
            Ok(())
        })
    }

    fn alerts(&self, limit: usize) -> TraceFuture<'_, Vec<AlertRecord>> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(TraceError::Unavailable)?;
            let text: String = sqlx::query_scalar(ALERTS_SQL)
                .bind(limit_of(limit))
                .fetch_one(pool)
                .await
                .map_err(db_error)?;
            parse(&text)
        })
    }
}
