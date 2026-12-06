//! Where travel profiles live. `PgTravelProfileStore` in production,
//! `InMemoryTravelProfileStore` in tests (injected with `AppState::with_travel_profiles`,
//! so tests reach no network).

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    pin::Pin,
    sync::Mutex,
};

use chrono::{DateTime, Duration, TimeZone, Utc};
use uuid::Uuid;

use super::model::{TravelProfile, TravelProfileInput};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// The account has no `profiles` row to attach a travel profile to.
    ProfileNotFound,
    /// The database's own checks refused values the api had accepted: the two copies of a
    /// code list drifted. It is still the client's input, so it is answered as `validation`.
    Rejected,
    /// No database configured, or it cannot be reached.
    Unavailable,
    Internal(String),
}

pub type StoreResult<T> = Result<T, StoreError>;
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = StoreResult<T>> + Send + 'a>>;

/// Every call acts as `user` and only ever touches that user's own profile.
pub trait TravelProfileStore: Send + Sync {
    /// The saved profile, or `TravelProfile::empty()` before the first save.
    fn get(&self, user: Uuid) -> StoreFuture<'_, TravelProfile>;
    /// Replaces the whole profile and returns what is now stored.
    fn put(&self, user: Uuid, input: TravelProfileInput) -> StoreFuture<'_, TravelProfile>;
}

/// Travel profiles kept in memory, for tests. Follows the rules of
/// `supabase/migrations/*_create_travel_profiles.sql` (pgTAP covers the real ones).
#[derive(Default)]
pub struct InMemoryTravelProfileStore {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// Accounts that have a `profiles` row.
    accounts: HashSet<Uuid>,
    profiles: HashMap<Uuid, TravelProfile>,
    /// Each save is one millisecond after the previous one, so `updatedAt` always moves.
    clock: i64,
}

impl Inner {
    fn tick(&mut self) -> DateTime<Utc> {
        self.clock += 1;
        Utc.timestamp_opt(1_796_169_600, 0) // 2026-12-02T00:00:00Z
            .single()
            .unwrap_or_default()
            + Duration::milliseconds(self.clock)
    }
}

impl InMemoryTravelProfileStore {
    /// Registers an account the way sign-up creates its `profiles` row.
    pub fn insert_account(&self, user: Uuid) {
        self.lock().accounts.insert(user);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl TravelProfileStore for InMemoryTravelProfileStore {
    fn get(&self, user: Uuid) -> StoreFuture<'_, TravelProfile> {
        Box::pin(async move {
            let inner = self.lock();
            Ok(inner
                .profiles
                .get(&user)
                .cloned()
                .unwrap_or_else(TravelProfile::empty))
        })
    }

    fn put(&self, user: Uuid, input: TravelProfileInput) -> StoreFuture<'_, TravelProfile> {
        Box::pin(async move {
            let mut inner = self.lock();
            if !inner.accounts.contains(&user) {
                return Err(StoreError::ProfileNotFound);
            }
            let saved = TravelProfile::saved(input, inner.tick());
            inner.profiles.insert(user, saved.clone());
            Ok(saved)
        })
    }
}
