//! Companions in Supabase Postgres.
//!
//! Every call runs in one transaction acting as the caller (`db::begin_as`), so the RLS policies
//! of `supabase/migrations/*_create_companions.sql` still decide what a user may read and write.
//! Other users' travel profiles are read only through `private.companion_candidates()` and
//! `private.search_companions()`, which return nothing unless the caller is public and leave out
//! blocks in either direction and accounts an admin hid.

use chrono::{DateTime, Utc};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    model::{
        BLOCKS_MAX, Block, Candidate, Lookup, Report, ReportInput, ReportReason, Standing, Traits,
    },
    store::{CompanionStore, StoreError, StoreFuture, StoreResult},
};
use crate::db::{Db, begin_as};

pub struct PgCompanionStore {
    db: Db,
}

impl PgCompanionStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn begin(&self, user: Uuid) -> StoreResult<Transaction<'static, Postgres>> {
        let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
        begin_as(pool, Some(user)).await.map_err(db_error)
    }
}

/// Connection trouble is 503; anything else is a bug or a refusal we did not foresee.
fn db_error(err: sqlx::Error) -> StoreError {
    match err {
        sqlx::Error::PoolTimedOut
        | sqlx::Error::PoolClosed
        | sqlx::Error::Io(_)
        | sqlx::Error::Tls(_) => {
            tracing::error!(%err, "database unreachable");
            StoreError::Unavailable
        }
        other => StoreError::Internal(other.to_string()),
    }
}

/// A failed write. The self check ran in the handler, so foreign_key_violation can only be
/// the caller or `{userId}` → `profiles`.
fn write_error(err: sqlx::Error) -> StoreError {
    let state = err.as_database_error().and_then(|d| d.code());
    match state.as_deref() {
        Some("23503") => StoreError::ProfileNotFound,
        _ => db_error(err),
    }
}

fn parse_time(text: &str) -> StoreResult<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .map(|t| t.to_utc())
        .map_err(|e| StoreError::Internal(format!("decoding a timestamp: {e}")))
}

fn parse_uuid(text: &str) -> StoreResult<Uuid> {
    Uuid::parse_str(text).map_err(|e| StoreError::Internal(format!("decoding a user id: {e}")))
}

// Every statement is a fixed literal; values reach it only through `.bind()`. sqlx is built
// without its uuid and chrono features, so those travel as text and are cast in SQL.

macro_rules! ts {
    ($col:literal) => {
        concat!(
            "to_char(",
            $col,
            r#" at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')"#
        )
    };
}

/// `$1` user, `$2` is_public. No row: no travel profile.
const SET_PUBLIC_SQL: &str = "update public.travel_profiles set is_public = $2
     where user_id = $1::uuid returning is_public";

/// `$1` user.
const OWN_PROFILE_SQL: &str = "select interests, pace, daily_budget, free_times, is_public
     from public.travel_profiles where user_id = $1::uuid";

const CANDIDATES_SQL: &str = "select candidate_id::text, display_name, bio, avatar_path,
            interests, pace, daily_budget, free_times
     from private.companion_candidates()";

/// `$1` the search text.
const SEARCH_SQL: &str = "select candidate_id::text, display_name, bio, avatar_path,
            interests, pace, daily_budget, free_times
     from private.search_companions($1)";

/// The columns of one block `b` with the blocked account `p`.
macro_rules! block_columns {
    () => {
        concat!("b.blocked_id::text, p.display_name, ", ts!("b.created_at"))
    };
}

/// `$1` user, `$2` limit.
const BLOCKS_SQL: &str = concat!(
    "select ",
    block_columns!(),
    " from public.user_blocks b join public.profiles p on p.id = b.blocked_id
     where b.blocker_id = $1::uuid
     order by b.created_at desc, b.blocked_id limit $2"
);

/// `$1` user, `$2` target. Blocking again keeps `created_at`.
const BLOCK_SQL: &str = "insert into public.user_blocks (blocker_id, blocked_id)
     values ($1::uuid, $2::uuid) on conflict (blocker_id, blocked_id) do nothing";

/// `$1` user, `$2` target.
const ONE_BLOCK_SQL: &str = concat!(
    "select ",
    block_columns!(),
    " from public.user_blocks b join public.profiles p on p.id = b.blocked_id
     where b.blocker_id = $1::uuid and b.blocked_id = $2::uuid"
);

/// `$1` user, `$2` target.
const UNBLOCK_SQL: &str =
    "delete from public.user_blocks where blocker_id = $1::uuid and blocked_id = $2::uuid";

/// `$1` user, `$2` target, `$3` reason, `$4` detail. `updated_at` on a second report comes
/// from the trigger `user_reports_touch_updated_at`.
const REPORT_SQL: &str = concat!(
    "insert into public.user_reports (reporter_id, reported_id, reason, detail)
     values ($1::uuid, $2::uuid, $3, $4)
     on conflict (reporter_id, reported_id)
       do update set reason = excluded.reason, detail = excluded.detail
     returning reason, detail, ",
    ts!("updated_at")
);

type OwnRow = (
    Vec<String>,
    Option<String>,
    Option<String>,
    Vec<String>,
    bool,
);

type CandidateRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Vec<String>,
    Option<String>,
    Option<String>,
    Vec<String>,
);

fn candidate_from_row(
    (id, display_name, bio, avatar_path, interests, pace, daily_budget, free_times): CandidateRow,
) -> StoreResult<Candidate> {
    Ok(Candidate {
        user_id: parse_uuid(&id)?,
        display_name,
        bio,
        avatar_path,
        traits: Traits::from_codes(
            &interests,
            pace.as_deref(),
            daily_budget.as_deref(),
            &free_times,
        ),
    })
}

/// The caller's own side, read in the transaction of the request.
async fn own_standing(
    tx: &mut Transaction<'static, Postgres>,
    user: Uuid,
) -> StoreResult<Standing> {
    let own: Option<OwnRow> = sqlx::query_as(OWN_PROFILE_SQL)
        .bind(user.to_string())
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?;
    Ok(match own {
        None => Standing::NoTravelProfile,
        Some((.., false)) => Standing::NotPublic,
        Some((interests, pace, daily_budget, free_times, true)) => {
            Standing::Public(Traits::from_codes(
                &interests,
                pace.as_deref(),
                daily_budget.as_deref(),
                &free_times,
            ))
        }
    })
}

fn lookup_from_rows(standing: Standing, rows: Vec<CandidateRow>) -> StoreResult<Lookup> {
    Ok(Lookup {
        standing,
        candidates: rows
            .into_iter()
            .map(candidate_from_row)
            .collect::<StoreResult<_>>()?,
    })
}

type BlockRow = (String, String, String);

fn block_from_row((id, display_name, at): BlockRow) -> StoreResult<Block> {
    Ok(Block {
        user_id: parse_uuid(&id)?,
        display_name,
        blocked_at: parse_time(&at)?,
    })
}

impl CompanionStore for PgCompanionStore {
    fn set_public(&self, user: Uuid, is_public: bool) -> StoreFuture<'_, bool> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            let row: Option<(bool,)> = sqlx::query_as(SET_PUBLIC_SQL)
                .bind(user.to_string())
                .bind(is_public)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
            let Some((stored,)) = row else {
                return Err(StoreError::TravelProfileNotFound);
            };
            tx.commit().await.map_err(db_error)?;
            Ok(stored)
        })
    }

    fn lookup(&self, user: Uuid) -> StoreFuture<'_, Lookup> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            let standing = own_standing(&mut tx, user).await?;
            let rows: Vec<CandidateRow> = if matches!(standing, Standing::Public(_)) {
                sqlx::query_as(CANDIDATES_SQL)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(db_error)?
            } else {
                Vec::new()
            };
            tx.commit().await.map_err(db_error)?;
            lookup_from_rows(standing, rows)
        })
    }

    fn search(&self, user: Uuid, q: String) -> StoreFuture<'_, Lookup> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            let standing = own_standing(&mut tx, user).await?;
            let rows: Vec<CandidateRow> = if matches!(standing, Standing::Public(_)) {
                sqlx::query_as(SEARCH_SQL)
                    .bind(q)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(db_error)?
            } else {
                Vec::new()
            };
            tx.commit().await.map_err(db_error)?;
            lookup_from_rows(standing, rows)
        })
    }

    fn blocks(&self, user: Uuid) -> StoreFuture<'_, Vec<Block>> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            let rows: Vec<BlockRow> = sqlx::query_as(BLOCKS_SQL)
                .bind(user.to_string())
                .bind(BLOCKS_MAX)
                .fetch_all(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            rows.into_iter().map(block_from_row).collect()
        })
    }

    fn block(&self, user: Uuid, target: Uuid) -> StoreFuture<'_, Block> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            sqlx::query(BLOCK_SQL)
                .bind(user.to_string())
                .bind(target.to_string())
                .execute(&mut *tx)
                .await
                .map_err(write_error)?;
            let row: BlockRow = sqlx::query_as(ONE_BLOCK_SQL)
                .bind(user.to_string())
                .bind(target.to_string())
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            block_from_row(row)
        })
    }

    fn unblock(&self, user: Uuid, target: Uuid) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            sqlx::query(UNBLOCK_SQL)
                .bind(user.to_string())
                .bind(target.to_string())
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)
        })
    }

    fn report(&self, user: Uuid, target: Uuid, input: ReportInput) -> StoreFuture<'_, Report> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            let (reason, detail, at): (String, Option<String>, String) = sqlx::query_as(REPORT_SQL)
                .bind(user.to_string())
                .bind(target.to_string())
                .bind(input.reason.as_str())
                .bind(input.detail)
                .fetch_one(&mut *tx)
                .await
                .map_err(write_error)?;
            tx.commit().await.map_err(db_error)?;
            Ok(Report {
                user_id: target,
                reason: ReportReason::parse(&reason).ok_or_else(|| {
                    StoreError::Internal(format!("stored report reason `{reason}` is unknown"))
                })?,
                detail,
                updated_at: parse_time(&at)?,
            })
        })
    }
}
