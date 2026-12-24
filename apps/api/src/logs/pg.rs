//! The stored log lines in Supabase Postgres (`supabase/migrations/*_api_logs.sql`, admin.md
//! 5.18). Everything runs as the pool's role, the table's owner: `api_logs` has RLS on and no
//! policy, so nobody else reads or writes it.

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};

use super::{
    model::{LogQuery, StoredLine},
    store::{LogError, LogFuture, LogResult, LogStore},
};
use crate::db::Db;

pub struct PgLogStore {
    db: Db,
}

impl PgLogStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

/// Connection trouble is 503; anything else is a bug. Logged under `logs::TARGET`, so never
/// stored.
fn db_error(err: sqlx::Error) -> LogError {
    match err {
        sqlx::Error::PoolTimedOut
        | sqlx::Error::PoolClosed
        | sqlx::Error::Io(_)
        | sqlx::Error::Tls(_) => {
            tracing::error!(%err, "database unreachable");
            LogError::Unavailable
        }
        other => LogError::Internal(other.to_string()),
    }
}

fn instant(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Micros, true)
}

fn limit_of(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

// Values reach the SQL only through `.bind()`; the statements are fixed literals.

/// `$1` a JSON array of `{ time, level, target, message, ids, line }`.
const INSERT_SQL: &str = r#"insert into public.api_logs ("time", level, target, message, ids, line)
     select x."time", x.level, x.target, x.message, x.ids, x.line
       from jsonb_to_recordset($1::jsonb)
         as x("time" timestamptz, level text, target text, message text, ids uuid[], line jsonb)"#;

/// `$1` from, `$2` to, `$3` an id or null, `$4` the levels or null, `$5` limit.
const SEARCH_SQL: &str = r#"select coalesce(json_agg(json_build_object(
       'time', to_char(l."time" at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
       'level', l.level, 'target', l.target, 'message', l.message, 'ids', l.ids, 'line', l.line)
       order by l."time" desc, l.id desc), '[]'::json)::text
     from (select * from public.api_logs
            where "time" >= $1::timestamptz and "time" <= $2::timestamptz
              and ($3::uuid is null or ids @> array[$3::uuid])
              and ($4::text[] is null or level = any($4::text[]))
            order by "time" desc, id desc
            limit $5) l"#;

/// `$1` the oldest time kept.
const DELETE_SQL: &str = r#"delete from public.api_logs where "time" < $1::timestamptz"#;

fn row(l: &StoredLine) -> Value {
    json!({
        "time": instant(l.time),
        "level": l.level,
        "target": l.target,
        "message": l.message,
        "ids": l.ids,
        "line": l.line,
    })
}

fn parse(text: &str) -> LogResult<Vec<StoredLine>> {
    serde_json::from_str(text).map_err(|e| LogError::Internal(format!("decoding a row: {e}")))
}

impl LogStore for PgLogStore {
    fn insert(&self, lines: Vec<StoredLine>) -> LogFuture<'_, ()> {
        Box::pin(async move {
            if lines.is_empty() {
                return Ok(());
            }
            let pool = self.db.pool().ok_or(LogError::Unavailable)?;
            let rows = Value::Array(lines.iter().map(row).collect());
            sqlx::query(INSERT_SQL)
                .bind(rows.to_string())
                .execute(pool)
                .await
                .map_err(db_error)?;
            Ok(())
        })
    }

    fn search(&self, query: LogQuery) -> LogFuture<'_, Vec<StoredLine>> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(LogError::Unavailable)?;
            let levels: Option<Vec<String>> = query
                .level
                .map(|l| l.levels().iter().map(|s| (*s).to_string()).collect());
            let text: String = sqlx::query_scalar(SEARCH_SQL)
                .bind(instant(query.from))
                .bind(instant(query.to))
                .bind(query.id.map(|id| id.to_string()))
                .bind(levels)
                .bind(limit_of(query.limit))
                .fetch_one(pool)
                .await
                .map_err(db_error)?;
            parse(&text)
        })
    }

    fn delete_before(&self, before: DateTime<Utc>) -> LogFuture<'_, u64> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(LogError::Unavailable)?;
            let done = sqlx::query(DELETE_SQL)
                .bind(instant(before))
                .execute(pool)
                .await
                .map_err(db_error)?;
            Ok(done.rows_affected())
        })
    }
}
