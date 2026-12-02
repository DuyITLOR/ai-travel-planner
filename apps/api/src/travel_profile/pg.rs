//! Travel profiles in Supabase Postgres.
//!
//! Every call runs in a transaction acting as the caller (`db::begin_as`), so the RLS policies
//! and column grants of `supabase/migrations/*_create_travel_profiles.sql` still decide what a
//! user may read and write; the code here only turns their refusals into clear errors.

use chrono::DateTime;
use uuid::Uuid;

use super::{
    model::{DailyBudget, FreeTime, Pace, TravelProfile, TravelProfileInput, in_contract_order},
    store::{StoreError, StoreFuture, StoreResult, TravelProfileStore},
};
use crate::db::{Db, begin_as};

pub struct PgTravelProfileStore {
    db: Db,
}

impl PgTravelProfileStore {
    pub fn new(db: Db) -> Self {
        Self { db }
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

// The SQL is assembled from literals at compile time (`concat!`), so every query is a
// `&'static str` and no value ever reaches it except through `.bind()`.

/// The columns of one profile. sqlx is built without its chrono feature, so the timestamp
/// travels as RFC 3339 text.
macro_rules! columns {
    () => {
        r#"interests, pace, daily_budget, free_times,
           to_char(updated_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')"#
    };
}

/// `$1` the caller's id.
const GET_SQL: &str = concat!(
    "select ",
    columns!(),
    " from public.travel_profiles where user_id = $1::uuid"
);

/// `$1` the caller's id, `$2` interests, `$3` pace, `$4` daily budget, `$5` free times.
/// Only these four columns are ever written: `updated_at` belongs to the database (its
/// default on insert, a trigger on update), and the column grants refuse anything else.
const PUT_SQL: &str = concat!(
    "insert into public.travel_profiles (user_id, interests, pace, daily_budget, free_times)
     values ($1::uuid, $2, $3, $4, $5)
     on conflict (user_id) do update
       set interests = excluded.interests, pace = excluded.pace,
           daily_budget = excluded.daily_budget, free_times = excluded.free_times
     returning ",
    columns!()
);

type Row = (
    Vec<String>,
    Option<String>,
    Option<String>,
    Vec<String>,
    String,
);

fn unknown(what: &str, code: &str) -> StoreError {
    StoreError::Internal(format!("stored {what} `{code}` is not a known code"))
}

/// The table only checks that the lists hold known codes, and the owner may write their row
/// through PostgREST as well: duplicates and any order can be stored. Section 3 promises
/// neither, so both lists are put in contract order here.
fn from_row(
    (interests, pace, daily_budget, free_times, updated_at): Row,
) -> StoreResult<TravelProfile> {
    let pace = pace
        .map(|c| Pace::parse(&c).ok_or_else(|| unknown("pace", &c)))
        .transpose()?;
    let daily_budget = daily_budget
        .map(|c| DailyBudget::parse(&c).ok_or_else(|| unknown("daily budget", &c)))
        .transpose()?;
    let mut free_times = free_times
        .iter()
        .map(|c| FreeTime::parse(c).ok_or_else(|| unknown("free time", c)))
        .collect::<StoreResult<Vec<_>>>()?;
    free_times.sort_unstable();
    free_times.dedup();
    let updated_at = DateTime::parse_from_rfc3339(&updated_at)
        .map_err(|e| StoreError::Internal(format!("decoding updated_at: {e}")))?
        .to_utc();
    Ok(TravelProfile {
        interests: in_contract_order(interests),
        pace,
        daily_budget,
        free_times,
        updated_at: Some(updated_at),
    })
}

impl TravelProfileStore for PgTravelProfileStore {
    fn get(&self, user: Uuid) -> StoreFuture<'_, TravelProfile> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
            let mut tx = begin_as(pool, Some(user)).await.map_err(db_error)?;
            let row: Option<Row> = sqlx::query_as(GET_SQL)
                .bind(user.to_string())
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            row.map_or_else(|| Ok(TravelProfile::empty()), from_row)
        })
    }

    fn put(&self, user: Uuid, input: TravelProfileInput) -> StoreFuture<'_, TravelProfile> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
            let mut tx = begin_as(pool, Some(user)).await.map_err(db_error)?;
            let interests: Vec<String> = input.interests.iter().map(|s| s.to_string()).collect();
            let free_times: Vec<String> = input
                .free_times
                .iter()
                .map(|f| f.as_str().to_string())
                .collect();
            let row: Row = sqlx::query_as(PUT_SQL)
                .bind(user.to_string())
                .bind(interests)
                .bind(input.pace.map(Pace::as_str))
                .bind(input.daily_budget.map(DailyBudget::as_str))
                .bind(free_times)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| {
                    let state = e.as_database_error().and_then(|d| d.code());
                    match state.as_deref() {
                        // foreign_key_violation: the only foreign key is user_id → profiles.
                        Some("23503") => StoreError::ProfileNotFound,
                        // check_violation: the database knows fewer codes than the api does.
                        Some("23514") => StoreError::Rejected,
                        _ => db_error(e),
                    }
                })?;
            tx.commit().await.map_err(db_error)?;
            from_row(row)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(interests: &[&str], free_times: &[&str]) -> Row {
        (
            interests.iter().map(|s| s.to_string()).collect(),
            Some("packed".into()),
            None,
            free_times.iter().map(|s| s.to_string()).collect(),
            "2026-12-02T03:15:20.123456Z".into(),
        )
    }

    /// Contract section 3: no duplicates, fixed order, whatever way the row was written.
    #[test]
    fn a_row_written_around_the_api_is_read_in_contract_order() {
        let profile = from_row(row(
            &["view", "cafe", "history", "cafe"],
            &["sunday", "saturday", "sunday"],
        ))
        .expect("a readable row");
        assert_eq!(profile.interests, ["history", "cafe", "view"]);
        assert_eq!(profile.free_times, [FreeTime::Saturday, FreeTime::Sunday]);
        assert_eq!(profile.pace, Some(Pace::Packed));
        assert_eq!(profile.daily_budget, None);
        assert!(profile.updated_at.is_some());
    }

    /// A code the database accepted but this build does not know is a server fault, not a
    /// silently dropped choice.
    #[test]
    fn an_unknown_stored_code_is_an_internal_error() {
        assert!(matches!(
            from_row(row(&["cafe"], &["monday"])),
            Err(StoreError::Internal(_))
        ));
    }
}
