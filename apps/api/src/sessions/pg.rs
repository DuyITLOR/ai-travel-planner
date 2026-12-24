//! Planning sessions in Supabase Postgres (`supabase/migrations/*_pa5_scope.sql`).
//!
//! The table has no grant for users: the api writes it with its own role, as it does
//! `place_reports`, and every statement but the admin list is scoped to the caller's own open
//! session by `user_id` and `saved_at is null`. Times travel as RFC 3339 text and are cast in SQL
//! (sqlx is built without its chrono feature).

use chrono::{DateTime, SecondsFormat, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    Closing, ListedSession, Mode, Session,
    store::{SessionError, SessionFuture, SessionResult, SessionStore},
};
use crate::db::Db;

pub struct PgSessionStore {
    db: Db,
}

impl PgSessionStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    fn pool(&self) -> SessionResult<&PgPool> {
        self.db.pool().ok_or(SessionError::Unavailable)
    }
}

/// Connection trouble is 503; anything else is a bug or a refusal we did not foresee.
fn db_error(err: sqlx::Error) -> SessionError {
    match err {
        sqlx::Error::PoolTimedOut
        | sqlx::Error::PoolClosed
        | sqlx::Error::Io(_)
        | sqlx::Error::Tls(_) => {
            tracing::error!(%err, "database unreachable");
            SessionError::Unavailable
        }
        other => SessionError::Internal(other.to_string()),
    }
}

fn text(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Micros, true)
}

macro_rules! ts {
    ($col:literal) => {
        concat!(
            "to_char(",
            $col,
            r#" at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')"#
        )
    };
}

/// The columns of a session `s`, in the order of `Row`.
macro_rules! session_columns {
    () => {
        concat!(
            "s.id::text, s.user_id::text, s.mode, ",
            ts!("s.opened_at"),
            ", ",
            ts!("s.saved_at"),
            ", s.itinerary_id::text, s.conversation_id::text, s.edits::bigint,
             s.checks_with_violations::bigint, s.violations_seen::bigint,
             s.rejected_saves::bigint, s.violations_blocked::bigint,
             s.agent_violations_blocked::bigint, s.elapsed_ms"
        )
    };
}

/// `$1` user, `$2` mode, `$3` opened at.
const OPEN_SQL: &str = concat!(
    "with s as (
       insert into public.plan_sessions (user_id, mode, opened_at)
       values ($1::uuid, $2, $3::timestamptz)
       returning *)
     select ",
    session_columns!(),
    " from s"
);

/// `$1` session, `$2` user: the caller's open session.
const OPEN_SESSION_SQL: &str = concat!(
    "select ",
    session_columns!(),
    " from public.plan_sessions s
     where s.id = $1::uuid and s.user_id = $2::uuid and s.saved_at is null"
);

/// `$1` session, `$2` user, `$3` violations.
const COUNT_CHECK_SQL: &str = "update public.plan_sessions
     set checks_with_violations = checks_with_violations + 1,
         violations_seen = violations_seen + $3
     where id = $1::uuid and user_id = $2::uuid and saved_at is null";

/// `$1` session, `$2` user, `$3` violations.
const COUNT_REJECTED_SQL: &str = "update public.plan_sessions
     set rejected_saves = rejected_saves + 1,
         violations_blocked = violations_blocked + $3
     where id = $1::uuid and user_id = $2::uuid and saved_at is null";

/// `$1` session, `$2` user, `$3` saved at, `$4` mode, `$5` itinerary, `$6` conversation,
/// `$7` edits, `$8` the agent's repaired violations.
const CLOSE_SQL: &str = concat!(
    "with s as (
       update public.plan_sessions
          set saved_at = $3::timestamptz, mode = $4, itinerary_id = $5::uuid,
              conversation_id = $6::uuid, edits = $7, agent_violations_blocked = $8,
              elapsed_ms = greatest(0,
                (extract(epoch from ($3::timestamptz - opened_at)) * 1000)::bigint)
        where id = $1::uuid and user_id = $2::uuid and saved_at is null
        returning *)
     select ",
    session_columns!(),
    " from s"
);

/// `$1` from, `$2` to, `$3` limit, with the owner's current display name.
const LIST_SQL: &str = concat!(
    "select ",
    session_columns!(),
    ", p.display_name
     from public.plan_sessions s
     left join public.profiles p on p.id = s.user_id
     where s.opened_at >= $1::timestamptz and s.opened_at <= $2::timestamptz
     order by s.opened_at desc, s.id
     limit $3"
);

type Row = (
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i64>,
    i64,
    i64,
    i64,
    i64,
    i64,
    Option<i64>,
);

type ListRow = (
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i64>,
    i64,
    i64,
    i64,
    i64,
    i64,
    Option<i64>,
    Option<String>,
);

fn bad(what: &str) -> SessionError {
    SessionError::Internal(format!("stored session has an unreadable {what}"))
}

fn uuid(text: &str, what: &str) -> SessionResult<Uuid> {
    Uuid::parse_str(text).map_err(|_| bad(what))
}

fn time(text: &str, what: &str) -> SessionResult<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .map(|t| t.to_utc())
        .map_err(|_| bad(what))
}

fn from_row(row: Row) -> SessionResult<Session> {
    let (
        id,
        user,
        mode,
        opened,
        saved,
        itinerary,
        conversation,
        edits,
        checks,
        seen,
        rejected,
        blocked,
        agent_blocked,
        elapsed,
    ) = row;
    Ok(Session {
        id: uuid(&id, "id")?,
        user: uuid(&user, "user")?,
        mode: mode
            .map(|m| Mode::parse(&m).ok_or_else(|| bad("mode")))
            .transpose()?,
        opened_at: time(&opened, "opened_at")?,
        saved_at: saved.map(|t| time(&t, "saved_at")).transpose()?,
        itinerary_id: itinerary.map(|t| uuid(&t, "itinerary")).transpose()?,
        conversation_id: conversation.map(|t| uuid(&t, "conversation")).transpose()?,
        edits,
        checks_with_violations: checks,
        violations_seen: seen,
        rejected_saves: rejected,
        violations_blocked: blocked,
        agent_violations_blocked: agent_blocked,
        elapsed_ms: elapsed,
    })
}

fn listed(row: ListRow) -> SessionResult<ListedSession> {
    let (a, b, c, d, e, f, g, h, i, j, k, l, m, n, name) = row;
    Ok(ListedSession {
        session: from_row((a, b, c, d, e, f, g, h, i, j, k, l, m, n))?,
        user_name: name,
    })
}

impl PgSessionStore {
    async fn count(&self, sql: &'static str, user: Uuid, id: Uuid, n: i64) -> SessionResult<bool> {
        let done = sqlx::query(sql)
            .bind(id.to_string())
            .bind(user.to_string())
            .bind(i32::try_from(n).unwrap_or(i32::MAX))
            .execute(self.pool()?)
            .await
            .map_err(db_error)?;
        Ok(done.rows_affected() > 0)
    }
}

impl SessionStore for PgSessionStore {
    fn open(
        &self,
        user: Uuid,
        mode: Option<Mode>,
        at: DateTime<Utc>,
    ) -> SessionFuture<'_, Session> {
        Box::pin(async move {
            let row: Row = sqlx::query_as(OPEN_SQL)
                .bind(user.to_string())
                .bind(mode.map(Mode::as_str))
                .bind(text(at))
                .fetch_one(self.pool()?)
                .await
                .map_err(|e| {
                    let code = e
                        .as_database_error()
                        .and_then(|d| d.code())
                        .map(|c| c.into_owned());
                    match code.as_deref() {
                        Some("23503") => SessionError::ProfileNotFound,
                        _ => db_error(e),
                    }
                })?;
            from_row(row)
        })
    }

    fn open_session(&self, user: Uuid, id: Uuid) -> SessionFuture<'_, Option<Session>> {
        Box::pin(async move {
            let row: Option<Row> = sqlx::query_as(OPEN_SESSION_SQL)
                .bind(id.to_string())
                .bind(user.to_string())
                .fetch_optional(self.pool()?)
                .await
                .map_err(db_error)?;
            row.map(from_row).transpose()
        })
    }

    fn count_check(&self, user: Uuid, id: Uuid, violations: i64) -> SessionFuture<'_, bool> {
        Box::pin(self.count(COUNT_CHECK_SQL, user, id, violations))
    }

    fn count_rejected(&self, user: Uuid, id: Uuid, violations: i64) -> SessionFuture<'_, bool> {
        Box::pin(self.count(COUNT_REJECTED_SQL, user, id, violations))
    }

    fn close(&self, user: Uuid, id: Uuid, closing: Closing) -> SessionFuture<'_, Option<Session>> {
        Box::pin(async move {
            let row: Option<Row> = sqlx::query_as(CLOSE_SQL)
                .bind(id.to_string())
                .bind(user.to_string())
                .bind(text(closing.saved_at))
                .bind(closing.mode.as_str())
                .bind(closing.itinerary_id.to_string())
                .bind(closing.conversation_id.map(|c| c.to_string()))
                .bind(i32::try_from(closing.edits).unwrap_or(i32::MAX))
                .bind(i32::try_from(closing.agent_violations_blocked).unwrap_or(i32::MAX))
                .fetch_optional(self.pool()?)
                .await
                .map_err(db_error)?;
            row.map(from_row).transpose()
        })
    }

    fn list(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        limit: i64,
    ) -> SessionFuture<'_, Vec<ListedSession>> {
        Box::pin(async move {
            let rows: Vec<ListRow> = sqlx::query_as(LIST_SQL)
                .bind(text(from))
                .bind(text(to))
                .bind(limit)
                .fetch_all(self.pool()?)
                .await
                .map_err(db_error)?;
            rows.into_iter().map(listed).collect()
        })
    }
}
