//! Saved itineraries in Supabase Postgres.
//!
//! Every call runs in one transaction acting as the caller (`db::begin_as`), so the RLS
//! policies and column grants of `supabase/migrations/*_create_itineraries.sql` still decide
//! what a user may read and write. An itinerary and its stops are written in that one
//! transaction: a reader never sees one without the other.
//!
//! A transaction that writes marks itself with `app.itinerary_writer = 'api'` first
//! ([`as_writer`]): the database refuses every write to the two tables without that mark, so a
//! client calling PostgREST with its own token cannot store a plan that skipped the rules
//! (contract, "Chỉ api ghi được lịch"; `supabase/migrations/*_itineraries_only_through_api.sql`).

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    model::{DAYS_MAX, Editor, Itinerary, ItineraryInput, LIST_MAX, Source, StoredStop, Summary},
    store::{ItineraryStore, SaveKey, StoreError, StoreFuture, StoreResult},
};
use crate::{
    agent::{
        model::{TripRequest, format_hhmm, parse_hhmm},
        validator::DraftItem,
    },
    db::{Db, begin_as},
};

/// Marks this transaction as the api writing itineraries; the mark ends with the transaction.
/// PostgREST clients run no SQL, so they cannot set it.
async fn as_writer(tx: &mut Transaction<'static, Postgres>) -> StoreResult<()> {
    sqlx::query("select set_config('app.itinerary_writer', 'api', true)")
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    Ok(())
}

pub struct PgItineraryStore {
    db: Db,
}

impl PgItineraryStore {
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

/// A failed write of the `itineraries` row. The foreign keys the caller can break are
/// `user_id` → `profiles` and `trip_id` → `trips` (`conversation_id` is looked up by the
/// statement itself); the policies refuse a trip the caller is not in (42501). The api checked
/// the trip first, so the last two only happen when the trip changed in between.
fn write_error(err: sqlx::Error) -> StoreError {
    let db = err.as_database_error();
    let state = db.and_then(|d| d.code());
    let constraint = db.and_then(|d| d.constraint());
    let trip_key = constraint == Some("itineraries_trip_id_fkey");
    let save_key = constraint == Some("itineraries_user_idempotency_key_idx");
    match state.as_deref() {
        Some("23505") if save_key => StoreError::KeyTaken,
        Some("23503") if trip_key => StoreError::TripNotFound,
        Some("42501") => StoreError::TripNotFound,
        Some("23503") => StoreError::ProfileNotFound,
        Some("23514") => StoreError::Rejected,
        _ => db_error(err),
    }
}

/// A failed write of the stops: an unknown place (foreign key) or a value a check refuses.
/// The validator ran first, so this only happens when place data changed in between.
fn stop_error(err: sqlx::Error) -> StoreError {
    let state = err.as_database_error().and_then(|d| d.code());
    match state.as_deref() {
        Some("23503" | "23514") => StoreError::Rejected,
        _ => db_error(err),
    }
}

// Every statement is a fixed literal; values reach it only through `.bind()`. sqlx is built
// without its uuid, chrono and json features, so those travel as text and are cast in SQL.

macro_rules! ts {
    ($col:literal) => {
        concat!(
            "to_char(",
            $col,
            r#" at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')"#
        )
    };
}

/// What every write returns after the id and the two times: the conversation kept, the saver,
/// the version and the editor's name. `version` and `updated_by` are set by the trigger of
/// `supabase/migrations/*_pa5_scope.sql`, never by the statement.
macro_rules! written_tail {
    () => {
        ", conversation_id::text, user_id::text, version::bigint,
          (select p.display_name from public.profiles p where p.id = $1::uuid)"
    };
}

/// `$1` user, `$2` title, `$3` day, `$4` start, `$5` end, `$6` people, `$7` budget,
/// `$8` interests, `$9` origin, `$10` source, `$11` conversation, `$12` number of days, `$13`
/// trip. A conversation that is not the caller's is stored as null (contract section 3.2).
const INSERT_SQL: &str = concat!(
    "insert into public.itineraries
       (user_id, title, day, start_time, end_time, people, budget_per_person_vnd, interests,
        origin, source, conversation_id, day_count, trip_id, idempotency_key,
        idempotency_fingerprint)
     values ($1::uuid, $2, $3::date, $4, $5, $6, $7, $8, $9, $10,
        (select c.id from public.agent_conversations c
          where c.id = $11::uuid and c.user_id = $1::uuid), $12, $13::uuid, $14, $15::jsonb)
     returning id::text, ",
    ts!("created_at"),
    ", ",
    ts!("updated_at"),
    written_tail!()
);

/// The caller's itinerary saved with an `Idempotency-Key` (`$2`), and the body it was saved with.
const FIND_KEY_SQL: &str = "select id::text, idempotency_fingerprint::text from public.itineraries
     where user_id = $1::uuid and idempotency_key = $2";

/// As `INSERT_SQL` without the key, plus `$14` the itinerary id and `$15` the version the
/// caller read (null: no comparison for an itinerary outside a trip, no match for one in a trip).
/// The saver or a member of its trip (contract section 4.5); a member keeps the stored
/// conversation. A stale `$15` matches no row, in this one statement.
const UPDATE_SQL: &str = concat!(
    "update public.itineraries i
        set title = $2, day = $3::date, start_time = $4, end_time = $5, people = $6,
            budget_per_person_vnd = $7, interests = $8, origin = $9, source = $10,
            conversation_id = case when i.user_id = $1::uuid
                                   then (select c.id from public.agent_conversations c
                                          where c.id = $11::uuid and c.user_id = $1::uuid)
                                   else i.conversation_id end,
            day_count = $12, trip_id = $13::uuid
      where i.id = $14::uuid
        and (i.user_id = $1::uuid
             or exists (select 1 from public.trip_members m
                         where m.trip_id = i.trip_id and m.user_id = $1::uuid))
        and (case when $15::bigint is null then i.trip_id is null
                  else i.version = $15::bigint end)
     returning id::text, ",
    ts!("created_at"),
    ", ",
    ts!("updated_at"),
    written_tail!()
);

/// `$1` the itinerary id: its version, when the caller can read it (after an update matched
/// nothing, to tell a stale version from a missing itinerary).
const VERSION_SQL: &str = "select version::bigint from public.itineraries where id = $1::uuid";

/// `$1` the itinerary id.
const DELETE_STOPS_SQL: &str = "delete from public.itinerary_stops where itinerary_id = $1::uuid";

/// `$1` the itinerary id, then one array per column: all stops in a single statement.
const INSERT_STOPS_SQL: &str = "insert into public.itinerary_stops
       (itinerary_id, day_index, position, place_id, start_time, end_time, items, note)
     select $1::uuid, t.day_index, t.position, t.place_id, t.start_time, t.end_time,
            t.items::jsonb, t.note
       from unnest($2::smallint[], $3::smallint[], $4::text[], $5::text[], $6::text[],
                   $7::text[], $8::text[])
         as t(day_index, position, place_id, start_time, end_time, items, note)";

/// `$1` the itinerary id, `$2` the caller: the caller's own, or one saved into a trip the
/// caller is a member of (contract section 4.4; the select policies say the same). The second
/// column is one JSON object of the saver, the trip, the version and the last editor: sqlx reads
/// tuples of at most 16 columns.
const GET_SQL: &str = concat!(
    "select i.id::text,
            jsonb_build_object(
              'author', i.user_id, 'trip', i.trip_id, 'version', i.version,
              'updatedBy', case when i.updated_by is null then null
                                else jsonb_build_object(
                                  'userId', i.updated_by,
                                  'displayName', (select p.display_name from public.profiles p
                                                   where p.id = i.updated_by)) end)::text,
            i.title, to_char(i.day, 'YYYY-MM-DD'), i.start_time, i.end_time,
            i.people::bigint, i.budget_per_person_vnd, i.interests, i.origin, i.source,
            i.conversation_id::text, i.day_count::bigint, ",
    ts!("i.created_at"),
    ", ",
    ts!("i.updated_at"),
    ",
            coalesce((select jsonb_agg(jsonb_build_object(
                        'day', s.day_index, 'placeId', s.place_id, 'start', s.start_time,
                        'end', s.end_time, 'items', s.items, 'note', s.note)
                        order by s.day_index, s.position)
                        from public.itinerary_stops s where s.itinerary_id = i.id),
                     '[]'::jsonb)::text
       from public.itineraries i
      where i.id = $1::uuid
        and (i.user_id = $2::uuid
             or exists (select 1 from public.trip_members m
                         where m.trip_id = i.trip_id and m.user_id = $2::uuid))"
);

macro_rules! list_sql {
    ($filter:literal) => {
        concat!(
            "select i.id::text, i.title, i.source, to_char(i.day, 'YYYY-MM-DD'), i.start_time,
                    i.end_time, i.people::bigint, i.day_count::bigint,
                    (select count(*) from public.itinerary_stops s where s.itinerary_id = i.id),
                    i.trip_id::text, ",
            ts!("i.updated_at"),
            "
               from public.itineraries i
              where ",
            $filter,
            "
              order by i.updated_at desc, i.id
              limit $2"
        )
    };
}

/// `$1` the caller, `$2` the limit.
const LIST_SQL: &str = list_sql!("i.user_id = $1::uuid");

/// `$1` the trip, `$2` the limit, `$3` the caller, who must be one of its members.
const LIST_TRIP_SQL: &str = list_sql!(
    "i.trip_id = $1::uuid
                and exists (select 1 from public.trip_members m
                             where m.trip_id = $1::uuid and m.user_id = $3::uuid)"
);

/// `$1` the itinerary id, `$2` the caller.
const DELETE_SQL: &str =
    "delete from public.itineraries where id = $1::uuid and user_id = $2::uuid";

/// `$1` conversation, `$2` caller: `pinnedIds` of the conversation's latest `selection` message
/// as JSON text, `[]` when there is none or the conversation is not the caller's (contract
/// section 3.2 "Điểm đã ghim").
const PINNED_SQL: &str = "select coalesce((
       select m.payload -> 'pinnedIds'
         from public.agent_messages m
         join public.agent_conversations c on c.id = m.conversation_id
        where m.conversation_id = $1::uuid and c.user_id = $2::uuid and m.kind = 'selection'
        order by m.id desc
        limit 1), '[]'::jsonb)::text";

/// Id, `created_at`, `updated_at`, the conversation that was kept, the saver, the version and the
/// caller's display name.
type WrittenRow = (
    String,
    String,
    String,
    Option<String>,
    String,
    i64,
    Option<String>,
);
type GetRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    i64,
    i64,
    Vec<String>,
    Option<String>,
    String,
    Option<String>,
    i64,
    String,
    String,
    String,
);
type ListRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    i64,
    i64,
    i64,
    Option<String>,
    String,
);

fn internal(what: &str) -> StoreError {
    StoreError::Internal(format!("stored itinerary has an unreadable {what}"))
}

fn parse_time(text: &str, what: &str) -> StoreResult<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .map(|t| t.to_utc())
        .map_err(|e| StoreError::Internal(format!("decoding {what}: {e}")))
}

fn parse_uuid(text: &str, what: &str) -> StoreResult<Uuid> {
    Uuid::parse_str(text).map_err(|_| internal(what))
}

fn items_json(items: &[DraftItem]) -> String {
    Value::Array(
        items
            .iter()
            .map(|i| json!({ "itemId": i.item_id, "quantity": i.quantity }))
            .collect(),
    )
    .to_string()
}

/// The stops as `GET_SQL` aggregates them.
fn stops_from_json(text: &str) -> StoreResult<Vec<StoredStop>> {
    let value: Value = serde_json::from_str(text).map_err(|_| internal("stop list"))?;
    let list = value.as_array().ok_or_else(|| internal("stop list"))?;
    list.iter()
        .map(|s| {
            let text_of = |name: &str| s.get(name).and_then(Value::as_str);
            let items = s
                .get("items")
                .and_then(Value::as_array)
                .ok_or_else(|| internal("item list"))?
                .iter()
                .map(|i| {
                    Some(DraftItem {
                        item_id: i.get("itemId")?.as_str()?.to_string(),
                        quantity: i.get("quantity")?.as_i64()?,
                    })
                })
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| internal("item"))?;
            Ok(StoredStop {
                // Rows written before trips of several days have no `day`: day 0.
                day: match s.get("day") {
                    None => 0,
                    Some(d) => d
                        .as_u64()
                        .and_then(|d| usize::try_from(d).ok())
                        .ok_or_else(|| internal("day"))?,
                },
                place_id: text_of("placeId")
                    .ok_or_else(|| internal("place id"))?
                    .to_string(),
                start: text_of("start")
                    .and_then(parse_hhmm)
                    .ok_or_else(|| internal("start time"))?,
                end: text_of("end")
                    .and_then(parse_hhmm)
                    .ok_or_else(|| internal("end time"))?,
                items,
                note: text_of("note").map(str::to_string),
            })
        })
        .collect()
}

/// The second column of `GET_SQL`.
struct Meta {
    author: Uuid,
    trip: Option<Uuid>,
    version: i64,
    updated_by: Option<Editor>,
}

fn meta_from_json(text: &str) -> StoreResult<Meta> {
    let v: Value = serde_json::from_str(text).map_err(|_| internal("saver"))?;
    let uuid_at =
        |value: &Value, what: &str| value.as_str().map(|t| parse_uuid(t, what)).transpose();
    let updated_by = match v.get("updatedBy") {
        None | Some(Value::Null) => None,
        Some(e) => Some(Editor {
            user_id: uuid_at(e.get("userId").unwrap_or(&Value::Null), "editor")?
                .ok_or_else(|| internal("editor"))?,
            display_name: e
                .get("displayName")
                .and_then(Value::as_str)
                .map(str::to_string),
        }),
    };
    Ok(Meta {
        author: uuid_at(v.get("author").unwrap_or(&Value::Null), "author")?
            .ok_or_else(|| internal("author"))?,
        trip: uuid_at(v.get("trip").unwrap_or(&Value::Null), "trip id")?,
        version: v
            .get("version")
            .and_then(Value::as_i64)
            .filter(|n| *n >= 1)
            .ok_or_else(|| internal("version"))?,
        updated_by,
    })
}

fn from_row(row: GetRow) -> StoreResult<Itinerary> {
    let (
        id,
        meta,
        title,
        day,
        start,
        end,
        people,
        budget,
        interests,
        origin,
        source,
        conversation,
        day_count,
        created,
        updated,
        stops,
    ) = row;
    let Meta {
        author,
        trip,
        version,
        updated_by,
    } = meta_from_json(&meta)?;
    Ok(Itinerary {
        id: parse_uuid(&id, "id")?,
        author,
        version,
        updated_by,
        input: ItineraryInput {
            title,
            source: Source::parse(&source).ok_or_else(|| internal("source"))?,
            conversation_id: conversation
                .map(|c| parse_uuid(&c, "conversation id"))
                .transpose()?,
            day_conversations: Vec::new(),
            trip_id: trip,
            origin,
            request: TripRequest {
                day,
                start,
                end,
                people,
                budget_per_person_vnd: budget,
                interests,
                // A saved itinerary keeps one folded amount (contract section 3.2).
                group_budget_vnd: None,
                member_caps_vnd: Vec::new(),
            },
            day_count: usize::try_from(day_count)
                .ok()
                .filter(|n| (1..=DAYS_MAX).contains(n))
                .ok_or_else(|| internal("day count"))?,
            stops: stops_from_json(&stops)?,
        },
        created_at: parse_time(&created, "created_at")?,
        updated_at: parse_time(&updated, "updated_at")?,
    })
}

/// Writes `stops` for `id`; the caller has already removed the old ones.
async fn insert_stops(
    tx: &mut Transaction<'static, Postgres>,
    id: &str,
    stops: &[StoredStop],
) -> StoreResult<()> {
    if stops.is_empty() {
        return Ok(());
    }
    // `stops` is in order of day and time: number each day's stops from 0.
    let small = |n: usize| i16::try_from(n).unwrap_or(i16::MAX);
    let days: Vec<i16> = stops.iter().map(|s| small(s.day)).collect();
    let positions: Vec<i16> = stops
        .iter()
        .enumerate()
        .map(|(i, s)| small(stops.iter().take(i).filter(|p| p.day == s.day).count()))
        .collect();
    let places: Vec<String> = stops.iter().map(|s| s.place_id.clone()).collect();
    let starts: Vec<String> = stops.iter().map(|s| format_hhmm(s.start)).collect();
    let ends: Vec<String> = stops.iter().map(|s| format_hhmm(s.end)).collect();
    let items: Vec<String> = stops.iter().map(|s| items_json(&s.items)).collect();
    let notes: Vec<Option<String>> = stops.iter().map(|s| s.note.clone()).collect();
    sqlx::query(INSERT_STOPS_SQL)
        .bind(id)
        .bind(days)
        .bind(positions)
        .bind(places)
        .bind(starts)
        .bind(ends)
        .bind(items)
        .bind(notes)
        .execute(&mut **tx)
        .await
        .map_err(stop_error)?;
    Ok(())
}

fn saved(row: WrittenRow, editor: Uuid, mut input: ItineraryInput) -> StoreResult<Itinerary> {
    let (id, created, updated, conversation, author, version, name) = row;
    // What was stored for the conversation: the saver's own, the one kept for a member, or none.
    input.conversation_id = conversation
        .map(|c| parse_uuid(&c, "conversation id"))
        .transpose()?;
    input.day_conversations.clear();
    Ok(Itinerary {
        id: parse_uuid(&id, "id")?,
        author: parse_uuid(&author, "author")?,
        input,
        version,
        updated_by: Some(Editor {
            user_id: editor,
            display_name: name,
        }),
        created_at: parse_time(&created, "created_at")?,
        updated_at: parse_time(&updated, "updated_at")?,
    })
}

fn summary_from_row(row: ListRow) -> StoreResult<Summary> {
    let (id, title, source, day, start, end, people, day_count, stop_count, trip, updated) = row;
    Ok(Summary {
        id: parse_uuid(&id, "id")?,
        title,
        source: Source::parse(&source).ok_or_else(|| internal("source"))?,
        day,
        start,
        end,
        people,
        day_count,
        stop_count,
        trip_id: trip.map(|t| parse_uuid(&t, "trip id")).transpose()?,
        updated_at: parse_time(&updated, "updated_at")?,
    })
}

impl PgItineraryStore {
    /// The itinerary row of `sql` (`INSERT_SQL`, or `UPDATE_SQL` with `id`), then its stops.
    /// `expected_version` is the version an update must find (contract section 4.5).
    async fn write(
        &self,
        user: Uuid,
        id: Option<Uuid>,
        input: ItineraryInput,
        key: Option<SaveKey>,
        expected_version: Option<i64>,
    ) -> StoreResult<Itinerary> {
        let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
        let mut tx = begin_as(pool, Some(user)).await.map_err(db_error)?;
        as_writer(&mut tx).await?;
        let r = &input.request;
        let query = sqlx::query_as(if id.is_some() { UPDATE_SQL } else { INSERT_SQL })
            .bind(user.to_string())
            .bind(&input.title)
            .bind(&r.day)
            .bind(&r.start)
            .bind(&r.end)
            .bind(i16::try_from(r.people).unwrap_or(i16::MAX))
            .bind(r.budget_per_person_vnd)
            .bind(&r.interests)
            .bind(&input.origin)
            .bind(input.source.as_str())
            .bind(input.conversation_id.map(|c| c.to_string()))
            .bind(i16::try_from(input.day_count).unwrap_or(i16::MAX))
            .bind(input.trip_id.map(|t| t.to_string()));
        let row: Option<WrittenRow> = match id {
            Some(id) => query.bind(id.to_string()).bind(expected_version),
            None => query
                .bind(key.as_ref().map(|k| k.key.clone()))
                .bind(key.as_ref().map(|k| k.fingerprint.to_string())),
        }
        .fetch_optional(&mut *tx)
        .await
        .map_err(write_error)?;
        // No row: the update matched nothing. Either the version moved (someone saved first) or
        // the caller may not edit it; told apart in the same transaction.
        let Some(row) = row else {
            return Err(match id {
                Some(id) => Self::why_not_updated(&mut tx, user, id, expected_version).await?,
                None => StoreError::NotFound,
            });
        };
        if id.is_some() {
            sqlx::query(DELETE_STOPS_SQL)
                .bind(&row.0)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
        }
        insert_stops(&mut tx, &row.0, &input.stops).await?;
        tx.commit().await.map_err(db_error)?;
        saved(row, user, input)
    }

    /// After an update matched no row: `Conflict` with the stored itinerary when the caller can
    /// read it and its version is not `expected` (or, with no `expected`, it is in a trip: section
    /// 4.5), else `NotFound`.
    async fn why_not_updated(
        tx: &mut Transaction<'static, Postgres>,
        user: Uuid,
        id: Uuid,
        expected: Option<i64>,
    ) -> StoreResult<StoreError> {
        if let Some(expected) = expected {
            let stored: Option<i64> = sqlx::query_scalar(VERSION_SQL)
                .bind(id.to_string())
                .fetch_optional(&mut **tx)
                .await
                .map_err(db_error)?;
            if stored.is_none_or(|v| v == expected) {
                return Ok(StoreError::NotFound);
            }
        }
        let row: Option<GetRow> = sqlx::query_as(GET_SQL)
            .bind(id.to_string())
            .bind(user.to_string())
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_error)?;
        let Some(row) = row else {
            return Ok(StoreError::NotFound);
        };
        let current = from_row(row)?;
        if expected.is_none() && current.input.trip_id.is_none() {
            return Ok(StoreError::NotFound);
        }
        Ok(StoreError::Conflict(Box::new(current)))
    }
}

impl ItineraryStore for PgItineraryStore {
    fn create(
        &self,
        user: Uuid,
        input: ItineraryInput,
        key: Option<SaveKey>,
    ) -> StoreFuture<'_, Itinerary> {
        Box::pin(self.write(user, None, input, key, None))
    }

    fn find_by_key(&self, user: Uuid, key: &str) -> StoreFuture<'_, Option<(Uuid, Value)>> {
        let key = key.to_string();
        Box::pin(async move {
            let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
            let mut tx = begin_as(pool, Some(user)).await.map_err(db_error)?;
            let row: Option<(String, String)> = sqlx::query_as(FIND_KEY_SQL)
                .bind(user.to_string())
                .bind(&key)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            let Some((id, fingerprint)) = row else {
                return Ok(None);
            };
            let id = Uuid::parse_str(&id).map_err(|e| StoreError::Internal(e.to_string()))?;
            let fingerprint = serde_json::from_str(&fingerprint)
                .map_err(|e| StoreError::Internal(e.to_string()))?;
            Ok(Some((id, fingerprint)))
        })
    }

    fn list(&self, user: Uuid) -> StoreFuture<'_, Vec<Summary>> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
            let mut tx = begin_as(pool, Some(user)).await.map_err(db_error)?;
            let rows: Vec<ListRow> = sqlx::query_as(LIST_SQL)
                .bind(user.to_string())
                .bind(LIST_MAX)
                .fetch_all(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            rows.into_iter().map(summary_from_row).collect()
        })
    }

    fn list_trip(&self, user: Uuid, trip: Uuid) -> StoreFuture<'_, Vec<Summary>> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
            let mut tx = begin_as(pool, Some(user)).await.map_err(db_error)?;
            let rows: Vec<ListRow> = sqlx::query_as(LIST_TRIP_SQL)
                .bind(trip.to_string())
                .bind(LIST_MAX)
                .bind(user.to_string())
                .fetch_all(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            rows.into_iter().map(summary_from_row).collect()
        })
    }

    fn get(&self, user: Uuid, id: Uuid) -> StoreFuture<'_, Itinerary> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
            let mut tx = begin_as(pool, Some(user)).await.map_err(db_error)?;
            let row: Option<GetRow> = sqlx::query_as(GET_SQL)
                .bind(id.to_string())
                .bind(user.to_string())
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            row.map_or(Err(StoreError::NotFound), from_row)
        })
    }

    fn replace(
        &self,
        user: Uuid,
        id: Uuid,
        input: ItineraryInput,
        expected_version: Option<i64>,
    ) -> StoreFuture<'_, Itinerary> {
        Box::pin(self.write(user, Some(id), input, None, expected_version))
    }

    fn delete(&self, user: Uuid, id: Uuid) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
            let mut tx = begin_as(pool, Some(user)).await.map_err(db_error)?;
            as_writer(&mut tx).await?;
            let done = sqlx::query(DELETE_SQL)
                .bind(id.to_string())
                .bind(user.to_string())
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            if done.rows_affected() == 0 {
                Err(StoreError::NotFound)
            } else {
                Ok(())
            }
        })
    }

    fn pinned_ids(&self, user: Uuid, conversation: Uuid) -> StoreFuture<'_, Vec<String>> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
            let mut tx = begin_as(pool, Some(user)).await.map_err(db_error)?;
            let text: String = sqlx::query_scalar(PINNED_SQL)
                .bind(conversation.to_string())
                .bind(user.to_string())
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            serde_json::from_str(&text)
                .map_err(|e| StoreError::Internal(format!("decoding pinnedIds: {e}")))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape `GET_SQL` aggregates, with a note and without.
    #[test]
    fn stops_are_read_back_from_the_aggregated_json() {
        let stops = stops_from_json(
            r#"[{"placeId":"p001","start":"08:30","end":"10:00",
                 "items":[{"itemId":"p001-ticket","quantity":2}],"note":"Cổng chính"},
                {"placeId":"p002","start":"10:30","end":"11:00","items":[],"note":null}]"#,
        )
        .expect("readable stops");
        assert_eq!(stops.len(), 2);
        assert_eq!(stops[0].start, 510);
        assert_eq!(stops[0].items[0].quantity, 2);
        assert_eq!(stops[0].note.as_deref(), Some("Cổng chính"));
        assert_eq!(stops[1].note, None);
    }

    /// Rows written before trips of several days carry no `day`: they are day 0.
    #[test]
    fn the_day_of_a_stop_is_read_back_and_defaults_to_the_first() {
        let stops = stops_from_json(
            r#"[{"placeId":"p001","start":"08:30","end":"10:00","items":[],"note":null},
                {"day":3,"placeId":"p002","start":"08:30","end":"10:00","items":[],"note":null}]"#,
        )
        .expect("readable stops");
        assert_eq!(stops[0].day, 0);
        assert_eq!(stops[1].day, 3);
        assert!(matches!(
            stops_from_json(
                r#"[{"day":-1,"placeId":"p001","start":"08:30","end":"10:00","items":[]}]"#
            ),
            Err(StoreError::Internal(_))
        ));
    }

    /// A stored value this build cannot read is a server fault, not a silently dropped stop.
    #[test]
    fn an_unreadable_stored_stop_is_an_internal_error() {
        assert!(matches!(
            stops_from_json(r#"[{"placeId":"p001","start":"8h","end":"10:00","items":[]}]"#),
            Err(StoreError::Internal(_))
        ));
    }

    #[test]
    fn items_are_written_as_the_json_the_table_expects() {
        let text = items_json(&[DraftItem {
            item_id: "p001-ticket".into(),
            quantity: 1,
        }]);
        assert_eq!(text, r#"[{"itemId":"p001-ticket","quantity":1}]"#);
    }
}
