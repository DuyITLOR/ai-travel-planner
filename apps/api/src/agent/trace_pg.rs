//! The traces of agent turns in Supabase Postgres (`supabase/migrations/*_create_agent_runs.sql`),
//! and the admin's read of every user's agent conversations (docs/contract/admin.md 5.11, 5.12).
//!
//! Everything runs as the pool's role, the tables' owner: `agent_runs` has RLS on and no policy,
//! so nobody else reads or writes it, and an admin's read of other users' conversations is what
//! 5.11 and 5.12 are for (the handler checked `is_admin` first).

use chrono::SecondsFormat;
use serde::de::DeserializeOwned;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    conversations::StoredMessage,
    trace::RunRecord,
    trace_store::{
        MESSAGES_MAX, RUNS_MAX, TraceError, TraceFuture, TraceResult, TraceStore,
        TracedConversation, TracedConversationDetail,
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
/// `$15` steps as JSON text.
const INSERT_SQL: &str = "insert into public.agent_runs
       (id, conversation_id, message_id, user_id, turn, started_at, elapsed_ms, tool_calls,
        model_calls, repair_rounds, prompt_tokens, completion_tokens, outcome, model, steps)
     values ($1::uuid, $2::uuid, $3, $4::uuid, $5, $6::timestamptz, $7, $8, $9, $10, $11, $12,
             $13, $14, $15::jsonb)";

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
       'completion_tokens', r.completion_tokens, 'steps', r.steps)
       order by r.started_at, r.id), '[]'::json)::text
     from (select * from public.agent_runs
           where conversation_id = $1::uuid
           order by started_at, id
           limit $2) r"#;

fn limit_of(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

impl TraceStore for PgTraceStore {
    fn record(&self, run: RunRecord) -> TraceFuture<'_, ()> {
        Box::pin(async move {
            let steps = serde_json::to_string(&run.steps)
                .map_err(|e| TraceError::Internal(format!("encoding the steps: {e}")))?;
            let pool = self.db.pool().ok_or(TraceError::Unavailable)?;
            sqlx::query(INSERT_SQL)
                .bind(run.run_id.to_string())
                .bind(run.conversation_id.to_string())
                .bind(run.message_id)
                .bind(run.user_id.to_string())
                .bind(run.turn.as_str())
                .bind(run.started_at.to_rfc3339_opts(SecondsFormat::Micros, true))
                .bind(int(run.elapsed_ms))
                .bind(int(run.tool_calls))
                .bind(int(run.model_calls))
                .bind(int(run.repair_rounds))
                .bind(int(run.prompt_tokens))
                .bind(int(run.completion_tokens))
                .bind(&run.outcome)
                .bind(&run.model)
                .bind(steps)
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
            let runs: Vec<RunRecord> = parse(&runs)?;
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
}
