//! The place notebook in Supabase Postgres.
//!
//! Every call runs in one transaction acting as the caller (`db::begin_as`; a guest reads
//! reviews as `anon`), so the RLS policies of `supabase/migrations/*_create_notebook.sql` still
//! decide what a user may read and write. The handler has already checked that the place
//! exists, and a review looks up the visit in its own transaction before it writes: the only
//! foreign key a write can still break is `user_id` → `profiles`.

use chrono::{DateTime, Utc};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    model::{
        NOTEBOOK_MAX, Notebook, PlaceReviews, PublicReview, REVIEWS_SHOWN, Review, ReviewInput,
        SavedPlace, Visit,
    },
    store::{NotebookStore, StoreError, StoreFuture, StoreResult},
};
use crate::{
    db::{Db, begin_as},
    posts::model::Author,
};

pub struct PgNotebookStore {
    db: Db,
}

impl PgNotebookStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn begin(&self, user: Option<Uuid>) -> StoreResult<Transaction<'static, Postgres>> {
        let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
        begin_as(pool, user).await.map_err(db_error)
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

/// A failed write. The place was checked by the handler, so foreign_key_violation can only be
/// `user_id` → `profiles`.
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

fn rating(value: i16) -> StoreResult<u8> {
    u8::try_from(value)
        .ok()
        .filter(|r| (1..=5).contains(r))
        .ok_or_else(|| StoreError::Internal(format!("stored rating {value} is out of range")))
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

/// `$1` user, `$2` limit.
const SAVED_SQL: &str = concat!(
    "select place_id, ",
    ts!("saved_at"),
    " from public.saved_places where user_id = $1::uuid
     order by saved_at desc, place_id desc limit $2"
);

/// The columns of one visit `v` with the caller's review `r` (left joined).
macro_rules! visit_columns {
    () => {
        concat!(
            "v.place_id, ",
            ts!("v.visited_at"),
            ", v.note, r.rating, r.body, ",
            ts!("r.updated_at")
        )
    };
}

/// `$1` user, `$2` limit.
const VISITS_SQL: &str = concat!(
    "select ",
    visit_columns!(),
    " from public.place_visits v
     left join public.place_reviews r on r.user_id = v.user_id and r.place_id = v.place_id
     where v.user_id = $1::uuid
     order by v.visited_at desc, v.place_id desc limit $2"
);

/// `$1` user, `$2` place.
const SAVE_SQL: &str = "insert into public.saved_places (user_id, place_id)
     values ($1::uuid, $2) on conflict (user_id, place_id) do nothing";

/// `$1` user, `$2` place.
const UNSAVE_SQL: &str =
    "delete from public.saved_places where user_id = $1::uuid and place_id = $2";

/// `$1` user, `$2` place, `$3` note. A second check-in keeps `visited_at`.
const CHECK_IN_SQL: &str = "insert into public.place_visits (user_id, place_id, note)
     values ($1::uuid, $2, $3)
     on conflict (user_id, place_id) do update set note = excluded.note";

/// `$1` user, `$2` place.
const ONE_VISIT_SQL: &str = concat!(
    "select ",
    visit_columns!(),
    " from public.place_visits v
     left join public.place_reviews r on r.user_id = v.user_id and r.place_id = v.place_id
     where v.user_id = $1::uuid and v.place_id = $2"
);

/// `$1` user, `$2` place: is there a visit to review? Locked, so it cannot go away before the
/// review is written.
const HAS_VISIT_SQL: &str = "select 1 from public.place_visits
     where user_id = $1::uuid and place_id = $2 for update";

/// `$1` user, `$2` place, `$3` rating, `$4` body. `updated_at` on a rewrite comes from the
/// trigger `place_reviews_touch_updated_at`.
const REVIEW_SQL: &str = concat!(
    "insert into public.place_reviews (user_id, place_id, rating, body)
     values ($1::uuid, $2, $3, $4)
     on conflict (user_id, place_id) do update set rating = excluded.rating, body = excluded.body
     returning rating, body, ",
    ts!("updated_at")
);

/// `$1` place.
const REVIEW_TOTALS_SQL: &str = "select count(*), coalesce(sum(rating), 0)::bigint
     from public.place_reviews where place_id = $1";

/// `$1` place, `$2` limit.
const LATEST_REVIEWS_SQL: &str = concat!(
    "select r.rating, r.body, ",
    ts!("r.updated_at"),
    ", a.id::text, a.display_name, a.avatar_path, a.is_verified_business
     from public.place_reviews r join public.profiles a on a.id = r.user_id
     where r.place_id = $1
     order by r.updated_at desc, r.user_id desc limit $2"
);

type VisitRow = (
    String,
    String,
    Option<String>,
    Option<i16>,
    Option<String>,
    Option<String>,
);

fn visit_from_row(
    (place_id, visited_at, note, rating_, body, updated_at): VisitRow,
) -> StoreResult<Visit> {
    let review = match (rating_, updated_at) {
        (Some(r), Some(at)) => Some(Review {
            rating: rating(r)?,
            body,
            updated_at: parse_time(&at)?,
        }),
        _ => None,
    };
    Ok(Visit {
        place_id,
        visited_at: parse_time(&visited_at)?,
        note,
        review,
    })
}

type ReviewRow = (i16, Option<String>, String);

fn review_from_row((r, body, updated_at): ReviewRow) -> StoreResult<Review> {
    Ok(Review {
        rating: rating(r)?,
        body,
        updated_at: parse_time(&updated_at)?,
    })
}

type PublicRow = (
    i16,
    Option<String>,
    String,
    String,
    String,
    Option<String>,
    bool,
);

fn public_from_row(
    (r, body, updated_at, id, display_name, avatar_path, is_verified_business): PublicRow,
) -> StoreResult<PublicReview> {
    Ok(PublicReview {
        review: review_from_row((r, body, updated_at))?,
        author: Author {
            id: Uuid::parse_str(&id)
                .map_err(|e| StoreError::Internal(format!("decoding a profile id: {e}")))?,
            display_name,
            avatar_path,
            is_verified_business,
        },
    })
}

impl NotebookStore for PgNotebookStore {
    fn notebook(&self, user: Uuid) -> StoreFuture<'_, Notebook> {
        Box::pin(async move {
            let mut tx = self.begin(Some(user)).await?;
            let saved: Vec<(String, String)> = sqlx::query_as(SAVED_SQL)
                .bind(user.to_string())
                .bind(NOTEBOOK_MAX)
                .fetch_all(&mut *tx)
                .await
                .map_err(db_error)?;
            let visits: Vec<VisitRow> = sqlx::query_as(VISITS_SQL)
                .bind(user.to_string())
                .bind(NOTEBOOK_MAX)
                .fetch_all(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            Ok(Notebook {
                saved: saved
                    .into_iter()
                    .map(|(place_id, at)| {
                        Ok(SavedPlace {
                            place_id,
                            saved_at: parse_time(&at)?,
                        })
                    })
                    .collect::<StoreResult<_>>()?,
                visits: visits
                    .into_iter()
                    .map(visit_from_row)
                    .collect::<StoreResult<_>>()?,
            })
        })
    }

    fn save(&self, user: Uuid, place_id: String) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            let mut tx = self.begin(Some(user)).await?;
            sqlx::query(SAVE_SQL)
                .bind(user.to_string())
                .bind(place_id)
                .execute(&mut *tx)
                .await
                .map_err(write_error)?;
            tx.commit().await.map_err(db_error)
        })
    }

    fn unsave(&self, user: Uuid, place_id: String) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            let mut tx = self.begin(Some(user)).await?;
            sqlx::query(UNSAVE_SQL)
                .bind(user.to_string())
                .bind(place_id)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)
        })
    }

    fn check_in(
        &self,
        user: Uuid,
        place_id: String,
        note: Option<String>,
    ) -> StoreFuture<'_, Visit> {
        Box::pin(async move {
            let mut tx = self.begin(Some(user)).await?;
            sqlx::query(CHECK_IN_SQL)
                .bind(user.to_string())
                .bind(&place_id)
                .bind(note)
                .execute(&mut *tx)
                .await
                .map_err(write_error)?;
            let row: VisitRow = sqlx::query_as(ONE_VISIT_SQL)
                .bind(user.to_string())
                .bind(&place_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            visit_from_row(row)
        })
    }

    fn review(&self, user: Uuid, place_id: String, input: ReviewInput) -> StoreFuture<'_, Review> {
        Box::pin(async move {
            let mut tx = self.begin(Some(user)).await?;
            let visit: Option<(i32,)> = sqlx::query_as(HAS_VISIT_SQL)
                .bind(user.to_string())
                .bind(&place_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
            if visit.is_none() {
                return Err(StoreError::CheckinRequired);
            }
            let row: ReviewRow = sqlx::query_as(REVIEW_SQL)
                .bind(user.to_string())
                .bind(&place_id)
                .bind(i16::from(input.rating))
                .bind(input.body)
                .fetch_one(&mut *tx)
                .await
                .map_err(write_error)?;
            tx.commit().await.map_err(db_error)?;
            review_from_row(row)
        })
    }

    fn place_reviews(
        &self,
        viewer: Option<Uuid>,
        place_id: String,
    ) -> StoreFuture<'_, PlaceReviews> {
        Box::pin(async move {
            let mut tx = self.begin(viewer).await?;
            let (count, rating_sum): (i64, i64) = sqlx::query_as(REVIEW_TOTALS_SQL)
                .bind(&place_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            let rows: Vec<PublicRow> = sqlx::query_as(LATEST_REVIEWS_SQL)
                .bind(&place_id)
                .bind(REVIEWS_SHOWN)
                .fetch_all(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            Ok(PlaceReviews {
                count,
                rating_sum,
                latest: rows
                    .into_iter()
                    .map(public_from_row)
                    .collect::<StoreResult<_>>()?,
            })
        })
    }
}
