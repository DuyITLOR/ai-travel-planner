//! The place data the agent reads (`places`, `menu_items`, `travel_times`, all public SELECT).
//! `PgPlaceStore` in production, `InMemoryPlaceStore` in tests (injected with
//! `AppState::with_places`, so tests reach no network). Nothing here writes.

use std::{collections::HashSet, future::Future, pin::Pin};

use serde::de::DeserializeOwned;

use super::model::{MenuItem, Place, TravelTime};
use crate::db::Db;

/// The rows a `search` returns at most; the 150-place data set fits whole.
pub const SEARCH_ROWS_MAX: i64 = 200;
/// The most ids one `places` call looks up (`PLACES_SQL` has the same limit).
pub const LOOKUP_IDS_MAX: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// No database configured, or it cannot be reached.
    Unavailable,
    Internal(String),
}

pub type StoreResult<T> = Result<T, StoreError>;
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = StoreResult<T>> + Send + 'a>>;

/// Filters of `search_places` that the database applies; opening time is checked by the caller.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlaceQuery {
    pub category: Option<String>,
    /// Part of the district name, case-insensitive.
    pub district: Option<String>,
    pub max_price_level: Option<i64>,
    pub interest: Option<String>,
}

pub trait PlaceStore: Send + Sync {
    /// Places with these ids, in no particular order; unknown ids are left out.
    fn places(&self, ids: &[String]) -> StoreFuture<'_, Vec<Place>>;
    /// Places that have at least one menu item and match `query`, by id.
    fn search(&self, query: PlaceQuery) -> StoreFuture<'_, Vec<Place>>;
    /// Menu items of these places.
    fn menus(&self, place_ids: &[String]) -> StoreFuture<'_, Vec<MenuItem>>;
    /// Travel times between every ordered pair of these places.
    fn travel_times(&self, place_ids: &[String]) -> StoreFuture<'_, Vec<TravelTime>>;
}

// ---------- Postgres ----------

pub struct PgPlaceStore {
    db: Db,
}

impl PgPlaceStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }
}

/// Connection trouble is 503; anything else is a bug.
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

fn parse<T: DeserializeOwned>(text: &str) -> StoreResult<T> {
    serde_json::from_str(text).map_err(|e| StoreError::Internal(format!("decoding a row: {e}")))
}

/// A text cell holding a JSON array, decoded into rows.
async fn json_rows<T: DeserializeOwned>(
    query: sqlx::query::QueryScalar<'_, sqlx::Postgres, String, sqlx::postgres::PgArguments>,
    pool: &sqlx::PgPool,
) -> StoreResult<T> {
    let text = query.fetch_one(pool).await.map_err(db_error)?;
    parse(&text)
}

impl PlaceStore for PgPlaceStore {
    fn places(&self, ids: &[String]) -> StoreFuture<'_, Vec<Place>> {
        let ids = ids.to_vec();
        Box::pin(async move {
            let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
            json_rows(sqlx::query_scalar(PLACES_SQL).bind(ids), pool).await
        })
    }

    fn search(&self, query: PlaceQuery) -> StoreFuture<'_, Vec<Place>> {
        Box::pin(async move {
            let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
            let q = sqlx::query_scalar(SEARCH_SQL)
                .bind(query.category)
                .bind(query.district)
                .bind(query.max_price_level)
                .bind(query.interest)
                .bind(SEARCH_ROWS_MAX);
            json_rows(q, pool).await
        })
    }

    fn menus(&self, place_ids: &[String]) -> StoreFuture<'_, Vec<MenuItem>> {
        let ids = place_ids.to_vec();
        Box::pin(async move {
            let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
            json_rows(sqlx::query_scalar(MENUS_SQL).bind(ids), pool).await
        })
    }

    fn travel_times(&self, place_ids: &[String]) -> StoreFuture<'_, Vec<TravelTime>> {
        let ids = place_ids.to_vec();
        Box::pin(async move {
            let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
            json_rows(sqlx::query_scalar(TRAVEL_SQL).bind(ids), pool).await
        })
    }
}

// Every query returns one text cell with a JSON array, like `posts::pg`; values only go
// in through `.bind()`.

/// `$1` place ids. Callers ask for at most `LOOKUP_IDS_MAX` ids.
const PLACES_SQL: &str = "select coalesce(json_agg(json_build_object(
       'id', p.id, 'name', p.name, 'category', p.category, 'district', p.district,
       'indoor_outdoor', p.indoor_outdoor, 'ticket_price_vnd', p.ticket_price_vnd,
       'price_level', p.price_level, 'typical_duration_min', p.typical_duration_min,
       'opening_hours', p.opening_hours, 'interests', p.interests) order by p.id), '[]'::json)::text
     from (select * from public.places where id = any($1) order by id limit 50) p";

/// `$1` category, `$2` district part, `$3` max price level, `$4` interest, `$5` limit.
/// The district is a bound value inside `ilike`: a `%` in it widens the match, nothing more.
const SEARCH_SQL: &str = "select coalesce(json_agg(json_build_object(
       'id', p.id, 'name', p.name, 'category', p.category, 'district', p.district,
       'indoor_outdoor', p.indoor_outdoor, 'ticket_price_vnd', p.ticket_price_vnd,
       'price_level', p.price_level, 'typical_duration_min', p.typical_duration_min,
       'opening_hours', p.opening_hours, 'interests', p.interests) order by p.id), '[]'::json)::text
     from (select * from public.places p
           where exists (select 1 from public.menu_items m where m.place_id = p.id)
             and ($1::text is null or p.category = $1::text)
             and ($2::text is null or p.district ilike '%' || $2::text || '%')
             and ($3::bigint is null or p.price_level <= $3::bigint)
             and ($4::text is null or $4::text = any(p.interests))
           order by p.id
           limit $5) p";

/// `$1` place ids. At most 12 places with at most a few dozen items each.
const MENUS_SQL: &str = "select coalesce(json_agg(json_build_object(
       'item_id', m.item_id, 'place_id', m.place_id, 'name', m.name,
       'kind', m.kind, 'price_vnd', m.price_vnd) order by m.place_id, m.item_id), '[]'::json)::text
     from (select * from public.menu_items where place_id = any($1)
           order by place_id, item_id limit 500) m";

/// `$1` place ids: only the pairs among them, at most 12 × 12.
const TRAVEL_SQL: &str = "select coalesce(json_agg(json_build_object(
       'from_place_id', t.from_place_id, 'to_place_id', t.to_place_id,
       'minutes', t.minutes)), '[]'::json)::text
     from (select * from public.travel_times
           where from_place_id = any($1) and to_place_id = any($1)
           limit 400) t";

// ---------- in memory ----------

/// The data set kept in memory, for tests.
#[derive(Debug, Clone, Default)]
pub struct InMemoryPlaceStore {
    pub places: Vec<Place>,
    pub menu: Vec<MenuItem>,
    pub travel: Vec<TravelTime>,
    /// Every call answers `Unavailable`, like a database that cannot be reached.
    pub unavailable: bool,
}

fn ready<'a, T: Send + 'a>(r: StoreResult<T>) -> StoreFuture<'a, T> {
    Box::pin(std::future::ready(r))
}

impl InMemoryPlaceStore {
    fn check(&self) -> StoreResult<()> {
        if self.unavailable {
            Err(StoreError::Unavailable)
        } else {
            Ok(())
        }
    }
}

impl PlaceStore for InMemoryPlaceStore {
    fn places(&self, ids: &[String]) -> StoreFuture<'_, Vec<Place>> {
        let wanted: HashSet<&String> = ids.iter().collect();
        ready(self.check().map(|()| {
            self.places
                .iter()
                .filter(|p| wanted.contains(&p.id))
                .cloned()
                .collect()
        }))
    }

    fn search(&self, query: PlaceQuery) -> StoreFuture<'_, Vec<Place>> {
        ready(self.check().map(|()| {
            let mut out: Vec<Place> = self
                .places
                .iter()
                .filter(|p| self.menu.iter().any(|m| m.place_id == p.id))
                .filter(|p| query.category.as_ref().is_none_or(|c| &p.category == c))
                .filter(|p| {
                    query
                        .district
                        .as_ref()
                        .is_none_or(|d| p.district.to_lowercase().contains(&d.to_lowercase()))
                })
                .filter(|p| query.max_price_level.is_none_or(|l| p.price_level <= l))
                .filter(|p| {
                    query
                        .interest
                        .as_ref()
                        .is_none_or(|i| p.interests.contains(i))
                })
                .cloned()
                .collect();
            out.sort_by(|a, b| a.id.cmp(&b.id));
            out
        }))
    }

    fn menus(&self, place_ids: &[String]) -> StoreFuture<'_, Vec<MenuItem>> {
        ready(self.check().map(|()| {
            self.menu
                .iter()
                .filter(|m| place_ids.contains(&m.place_id))
                .cloned()
                .collect()
        }))
    }

    fn travel_times(&self, place_ids: &[String]) -> StoreFuture<'_, Vec<TravelTime>> {
        ready(self.check().map(|()| {
            self.travel
                .iter()
                .filter(|t| {
                    place_ids.contains(&t.from_place_id) && place_ids.contains(&t.to_place_id)
                })
                .cloned()
                .collect()
        }))
    }
}
