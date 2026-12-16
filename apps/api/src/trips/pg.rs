//! Trips in Supabase Postgres.
//!
//! Every call runs in one transaction acting as the caller (`db::begin_as`), so the RLS
//! policies and column grants of `supabase/migrations/*_create_trips.sql` still decide what a
//! user may read and write: a stranger's read finds no row, and only the caller's own
//! `cap_vnd` can be updated. The code here asks in the contract's order, to answer with the
//! right problem, and turns the database's refusals into `StoreError`.

use chrono::DateTime;
use serde::Deserialize;
use uuid::Uuid;

use super::{
    model::{Invite, LIST_LIMIT, Member, NewTrip, Trip, TripPatch},
    store::{StoreError, StoreFuture, StoreResult, TripStore},
};
use crate::db::{Db, begin_as};

pub struct PgTripStore {
    db: Db,
}

impl PgTripStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

fn sql_state(err: &sqlx::Error) -> Option<String> {
    err.as_database_error()
        .and_then(|e| e.code())
        .map(|c| c.into_owned())
}

/// Connection trouble is 503; the `private.*` functions' own codes are its answers (migration,
/// "vào nhóm bằng link mời"); anything else is a bug or a refusal we did not foresee.
fn db_error(err: sqlx::Error) -> StoreError {
    match sql_state(&err).as_deref() {
        Some("ATP01") => return StoreError::InviteNotFound,
        Some("ATP02") => return StoreError::InviteExpired,
        Some("ATP03") => return StoreError::TripFull,
        // ATP05 and ATP06 from remove_trip_member / transfer_trip (migration
        // `*_trips_leave_remove_delete.sql`).
        Some("ATP05") => return StoreError::MemberNotFound,
        Some("ATP06") => return StoreError::OwnerCannotLeave,
        // ATP04 from join_trip; 23503 is the owner_id foreign key of a new trip.
        Some("ATP04" | "23503") => return StoreError::ProfileNotFound,
        _ => {}
    }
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

/// One trip with its members as JSON, in the order they joined. sqlx is built without its
/// chrono feature, so timestamps travel as RFC 3339 text. The token is hidden once expired.
macro_rules! trip_columns {
    () => {
        r#"t.id::text, t.name, t.owner_id::text, t.budget_vnd,
           case when t.invite_expires_at > now() then t.invite_token end,
           to_char(t.invite_expires_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
           to_char(t.created_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
           coalesce((
             select json_agg(json_build_object(
                      'userId', m.user_id, 'displayName', p.display_name,
                      'avatarPath', p.avatar_path, 'capVnd', m.cap_vnd)
                    order by m.joined_at, m.user_id)
             from public.trip_members m join public.profiles p on p.id = m.user_id
             where m.trip_id = t.id), '[]')::text"#
    };
}

/// `$1` the trip. RLS returns no row to a stranger.
const GET_SQL: &str = concat!(
    "select ",
    trip_columns!(),
    " from public.trips t where t.id = $1::uuid"
);

/// `$1` the caller, `$2` the limit.
const LIST_SQL: &str = concat!(
    "select ",
    trip_columns!(),
    " from public.trips t
      where t.id in (select trip_id from public.trip_members where user_id = $1::uuid)
      order by t.created_at desc, t.id desc
      limit $2"
);

/// `$1` id, `$2` owner, `$3` name, `$4` total. No `returning`: the caller can read the row
/// only once the after-insert trigger has made them a member. Token and expiry are defaults.
const INSERT_SQL: &str = "insert into public.trips (id, owner_id, name, budget_vnd)
     values ($1::uuid, $2::uuid, $3, $4)";

/// `$1` trip, `$2` new name or null, `$3` new total or null.
const UPDATE_SQL: &str = "update public.trips
        set name = coalesce($2, name), budget_vnd = coalesce($3, budget_vnd)
      where id = $1::uuid";

/// `$1` trip, `$2` the caller, `$3` cap or null. The policy allows only the caller's own row.
const CAP_SQL: &str = "update public.trip_members set cap_vnd = $3
      where trip_id = $1::uuid and user_id = $2::uuid";

/// `$1` trip. Only the database sets the token and its expiry (migration
/// `*_trips_invite_set_by_database.sql`): the caller has no write grant on those columns.
const INVITE_SQL: &str = "select private.renew_trip_invite($1::uuid)";

/// `$1` token. Checks profile, token, expiry, membership and room (contract 4.7, 6-10).
const JOIN_SQL: &str = "select private.join_trip($1)::text";

/// `$1` trip, `$2` the member who goes. The function checks again who may remove whom and
/// deletes that member's itineraries in the trip in the same transaction (contract 4.8).
const REMOVE_SQL: &str = "select private.remove_trip_member($1::uuid, $2::uuid)";

/// `$1` trip, `$2` the new owner. `owner_id` has no update grant: only the function moves it.
const TRANSFER_SQL: &str = "select private.transfer_trip($1::uuid, $2::uuid)";

/// `$1` trip. Members and itineraries cascade (contract 4.10).
const DELETE_SQL: &str = "select private.delete_trip($1::uuid)";

type Row = (
    String,
    String,
    String,
    i64,
    Option<String>,
    String,
    String,
    String,
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MemberRow {
    user_id: Uuid,
    display_name: String,
    avatar_path: Option<String>,
    cap_vnd: Option<i64>,
}

fn internal(what: &str, e: impl std::fmt::Display) -> StoreError {
    StoreError::Internal(format!("decoding {what}: {e}"))
}

fn uuid(text: &str) -> StoreResult<Uuid> {
    Uuid::parse_str(text).map_err(|e| internal("an id", e))
}

fn time(text: &str) -> StoreResult<DateTime<chrono::Utc>> {
    DateTime::parse_from_rfc3339(text)
        .map(|t| t.to_utc())
        .map_err(|e| internal("a timestamp", e))
}

fn from_row(
    (id, name, owner, budget_vnd, token, expires_at, created_at, members): Row,
) -> StoreResult<Trip> {
    let members: Vec<MemberRow> =
        serde_json::from_str(&members).map_err(|e| internal("members", e))?;
    let invite = token
        .map(|token| -> StoreResult<Invite> {
            Ok(Invite {
                token,
                expires_at: time(&expires_at)?,
            })
        })
        .transpose()?;
    Ok(Trip {
        id: uuid(&id)?,
        name,
        owner_id: uuid(&owner)?,
        budget_vnd,
        members: members
            .into_iter()
            .map(|m| Member {
                user_id: m.user_id,
                display_name: m.display_name,
                avatar_path: m.avatar_path,
                cap_vnd: m.cap_vnd,
            })
            .collect(),
        invite,
        created_at: time(&created_at)?,
    })
}

type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

impl PgTripStore {
    async fn begin(&self, user: Uuid) -> StoreResult<Tx> {
        let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
        begin_as(pool, Some(user)).await.map_err(db_error)
    }
}

/// The trip if the caller is a member, else `TripNotFound`.
async fn load(tx: &mut Tx, trip: Uuid) -> StoreResult<Trip> {
    let row: Option<Row> = sqlx::query_as(GET_SQL)
        .bind(trip.to_string())
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?;
    row.map_or(Err(StoreError::TripNotFound), from_row)
}

async fn finish(mut tx: Tx, trip: Uuid) -> StoreResult<Trip> {
    let trip = load(&mut tx, trip).await?;
    tx.commit().await.map_err(db_error)?;
    Ok(trip)
}

async fn owned(tx: &mut Tx, user: Uuid, trip: Uuid) -> StoreResult<()> {
    if load(tx, trip).await?.owner_id == user {
        Ok(())
    } else {
        Err(StoreError::NotOwner)
    }
}

impl TripStore for PgTripStore {
    fn create(&self, user: Uuid, input: NewTrip) -> StoreFuture<'_, Trip> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            let id = Uuid::new_v4();
            sqlx::query(INSERT_SQL)
                .bind(id.to_string())
                .bind(user.to_string())
                .bind(&input.name)
                .bind(input.budget_vnd)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            finish(tx, id).await
        })
    }

    fn list(&self, user: Uuid) -> StoreFuture<'_, Vec<Trip>> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            let rows: Vec<Row> = sqlx::query_as(LIST_SQL)
                .bind(user.to_string())
                .bind(LIST_LIMIT)
                .fetch_all(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            rows.into_iter().map(from_row).collect()
        })
    }

    fn get(&self, user: Uuid, trip: Uuid) -> StoreFuture<'_, Trip> {
        Box::pin(async move { finish(self.begin(user).await?, trip).await })
    }

    fn update(&self, user: Uuid, trip: Uuid, patch: TripPatch) -> StoreFuture<'_, Trip> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            owned(&mut tx, user, trip).await?;
            sqlx::query(UPDATE_SQL)
                .bind(trip.to_string())
                .bind(patch.name)
                .bind(patch.budget_vnd)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            finish(tx, trip).await
        })
    }

    fn set_cap(
        &self,
        user: Uuid,
        trip: Uuid,
        target: Uuid,
        cap_vnd: Option<i64>,
    ) -> StoreFuture<'_, Trip> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            load(&mut tx, trip).await?;
            if target != user {
                return Err(StoreError::NotOwnCap);
            }
            sqlx::query(CAP_SQL)
                .bind(trip.to_string())
                .bind(user.to_string())
                .bind(cap_vnd)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            finish(tx, trip).await
        })
    }

    fn new_invite(&self, user: Uuid, trip: Uuid) -> StoreFuture<'_, Trip> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            owned(&mut tx, user, trip).await?;
            sqlx::query(INVITE_SQL)
                .bind(trip.to_string())
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            finish(tx, trip).await
        })
    }

    fn join(&self, user: Uuid, token: String) -> StoreFuture<'_, Trip> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            let (id,): (String,) = sqlx::query_as(JOIN_SQL)
                .bind(token)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            finish(tx, uuid(&id)?).await
        })
    }

    fn remove(&self, user: Uuid, trip: Uuid, target: Uuid) -> StoreFuture<'_, Option<Trip>> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            // 3. Membership, then 4-5 in the contract's order, before the function's own checks.
            let current = load(&mut tx, trip).await?;
            if target == user {
                if current.owner_id == user {
                    return Err(StoreError::OwnerCannotLeave);
                }
            } else if current.owner_id != user {
                return Err(StoreError::NotOwner);
            } else if !current.is_member(target) {
                return Err(StoreError::MemberNotFound);
            }
            run(&mut tx, REMOVE_SQL, trip, Some(target)).await?;
            if target == user {
                tx.commit().await.map_err(db_error)?;
                Ok(None)
            } else {
                finish(tx, trip).await.map(Some)
            }
        })
    }

    fn transfer(&self, user: Uuid, trip: Uuid, target: Uuid) -> StoreFuture<'_, Trip> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            let current = load(&mut tx, trip).await?;
            if current.owner_id != user {
                return Err(StoreError::NotOwner);
            }
            if !current.is_member(target) {
                return Err(StoreError::MemberNotFound);
            }
            run(&mut tx, TRANSFER_SQL, trip, Some(target)).await?;
            finish(tx, trip).await
        })
    }

    fn delete(&self, user: Uuid, trip: Uuid) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            owned(&mut tx, user, trip).await?;
            run(&mut tx, DELETE_SQL, trip, None).await?;
            tx.commit().await.map_err(db_error)
        })
    }
}

/// Calls one of the `private.*` functions above with the trip and, if it takes one, a user.
async fn run(tx: &mut Tx, sql: &'static str, trip: Uuid, user: Option<Uuid>) -> StoreResult<()> {
    let mut query = sqlx::query(sql).bind(trip.to_string());
    if let Some(user) = user {
        query = query.bind(user.to_string());
    }
    query.execute(&mut **tx).await.map_err(db_error)?;
    Ok(())
}
