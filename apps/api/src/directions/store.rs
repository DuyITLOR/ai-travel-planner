//! The coordinates of places, read from `places` (docs/contract/directions.md section 4.1,
//! step 3). A trait of its own rather than a method of `agent::store::PlaceStore`, so the
//! place stores written for other tests need no new method. Nothing here writes.

use std::collections::HashMap;

pub use crate::agent::store::{StoreError, StoreFuture};
use crate::db::Db;

/// One place's `(id, lat, lon)`.
pub type Coords = (String, f64, f64);

pub trait PlaceCoords: Send + Sync {
    /// The places with these ids, in no particular order; unknown ids are left out.
    fn coords(&self, ids: &[String]) -> StoreFuture<'_, Vec<Coords>>;
}

pub struct PgPlaceCoords {
    db: Db,
}

impl PgPlaceCoords {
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

const COORDS_SQL: &str = "select id, lat, lon from places where id = any($1)";

impl PlaceCoords for PgPlaceCoords {
    fn coords(&self, ids: &[String]) -> StoreFuture<'_, Vec<Coords>> {
        let ids = ids.to_vec();
        Box::pin(async move {
            let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
            sqlx::query_as(COORDS_SQL)
                .bind(ids)
                .fetch_all(pool)
                .await
                .map_err(db_error)
        })
    }
}

/// Coordinates kept in memory, for tests.
#[derive(Debug, Clone, Default)]
pub struct InMemoryPlaceCoords {
    /// `id` → `(lat, lon)`.
    pub places: HashMap<String, (f64, f64)>,
    /// Every call answers `Unavailable`, like a database that cannot be reached.
    pub unavailable: bool,
}

impl InMemoryPlaceCoords {
    pub fn with(mut self, id: &str, lat: f64, lon: f64) -> Self {
        self.places.insert(id.to_string(), (lat, lon));
        self
    }
}

impl PlaceCoords for InMemoryPlaceCoords {
    fn coords(&self, ids: &[String]) -> StoreFuture<'_, Vec<Coords>> {
        let answer = if self.unavailable {
            Err(StoreError::Unavailable)
        } else {
            Ok(ids
                .iter()
                .filter_map(|id| {
                    self.places
                        .get(id)
                        .map(|(lat, lon)| (id.clone(), *lat, *lon))
                })
                .collect())
        };
        Box::pin(std::future::ready(answer))
    }
}
