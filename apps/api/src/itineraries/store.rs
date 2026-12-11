//! Where saved itineraries live. `PgItineraryStore` in production, `InMemoryItineraryStore`
//! in tests (injected with `AppState::with_itineraries`, so tests reach no network).

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    pin::Pin,
    sync::Mutex,
};

use chrono::{DateTime, Duration, TimeZone, Utc};
use uuid::Uuid;

use super::model::{Itinerary, ItineraryInput, LIST_MAX, Summary};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// No itinerary with this id, or it belongs to someone else: the caller cannot tell which.
    NotFound,
    /// The account has no `profiles` row to attach an itinerary to.
    ProfileNotFound,
    /// The database's own checks refused values the api had accepted. It is still the client's
    /// input, so it is answered as `validation`.
    Rejected,
    /// No database configured, or it cannot be reached.
    Unavailable,
    Internal(String),
}

pub type StoreResult<T> = Result<T, StoreError>;
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = StoreResult<T>> + Send + 'a>>;

/// Every call acts as `user` and only ever touches that user's own itineraries.
pub trait ItineraryStore: Send + Sync {
    fn create(&self, user: Uuid, input: ItineraryInput) -> StoreFuture<'_, Itinerary>;
    /// The caller's itineraries, last saved first, at most `LIST_MAX`.
    fn list(&self, user: Uuid) -> StoreFuture<'_, Vec<Summary>>;
    fn get(&self, user: Uuid, id: Uuid) -> StoreFuture<'_, Itinerary>;
    /// Replaces the whole itinerary; `created_at` stays.
    fn replace(&self, user: Uuid, id: Uuid, input: ItineraryInput) -> StoreFuture<'_, Itinerary>;
    fn delete(&self, user: Uuid, id: Uuid) -> StoreFuture<'_, ()>;
}

/// Itineraries kept in memory, for tests. Follows the rules of
/// `supabase/migrations/*_create_itineraries.sql`.
#[derive(Default)]
pub struct InMemoryItineraryStore {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// Accounts that have a `profiles` row.
    accounts: HashSet<Uuid>,
    /// Conversations and their owners, for `conversation_id`.
    conversations: HashMap<Uuid, Uuid>,
    itineraries: HashMap<Uuid, (Uuid, Itinerary)>,
    /// Each write is one millisecond after the previous one, so `updatedAt` always moves.
    clock: i64,
}

impl Inner {
    fn tick(&mut self) -> DateTime<Utc> {
        self.clock += 1;
        Utc.timestamp_opt(1_796_860_800, 0) // 2026-12-10T00:00:00Z
            .single()
            .unwrap_or_default()
            + Duration::milliseconds(self.clock)
    }

    /// A conversation that is not the caller's is stored as none (contract section 3.2).
    fn own_conversation(&self, user: Uuid, mut input: ItineraryInput) -> ItineraryInput {
        input.conversation_id = input
            .conversation_id
            .filter(|c| self.conversations.get(c) == Some(&user));
        input
    }
}

impl InMemoryItineraryStore {
    /// Registers an account the way sign-up creates its `profiles` row.
    pub fn insert_account(&self, user: Uuid) {
        self.lock().accounts.insert(user);
    }

    /// Registers an agent conversation of `user`.
    pub fn insert_conversation(&self, user: Uuid, conversation: Uuid) {
        self.lock().conversations.insert(conversation, user);
    }

    pub fn len(&self) -> usize {
        self.lock().itineraries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl ItineraryStore for InMemoryItineraryStore {
    fn create(&self, user: Uuid, input: ItineraryInput) -> StoreFuture<'_, Itinerary> {
        Box::pin(async move {
            let mut inner = self.lock();
            if !inner.accounts.contains(&user) {
                return Err(StoreError::ProfileNotFound);
            }
            let now = inner.tick();
            let itinerary = Itinerary {
                id: Uuid::new_v4(),
                input: inner.own_conversation(user, input),
                created_at: now,
                updated_at: now,
            };
            inner
                .itineraries
                .insert(itinerary.id, (user, itinerary.clone()));
            Ok(itinerary)
        })
    }

    fn list(&self, user: Uuid) -> StoreFuture<'_, Vec<Summary>> {
        Box::pin(async move {
            let inner = self.lock();
            let mut list: Vec<Summary> = inner
                .itineraries
                .values()
                .filter(|(owner, _)| *owner == user)
                .map(|(_, it)| Summary {
                    id: it.id,
                    title: it.input.title.clone(),
                    source: it.input.source,
                    day: it.input.request.day.clone(),
                    start: it.input.request.start.clone(),
                    end: it.input.request.end.clone(),
                    people: it.input.request.people,
                    day_count: i64::try_from(it.input.day_count).unwrap_or(i64::MAX),
                    stop_count: i64::try_from(it.input.stops.len()).unwrap_or(i64::MAX),
                    updated_at: it.updated_at,
                })
                .collect();
            list.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
            list.truncate(usize::try_from(LIST_MAX).unwrap_or(usize::MAX));
            Ok(list)
        })
    }

    fn get(&self, user: Uuid, id: Uuid) -> StoreFuture<'_, Itinerary> {
        Box::pin(async move {
            let inner = self.lock();
            match inner.itineraries.get(&id) {
                Some((owner, it)) if *owner == user => Ok(it.clone()),
                _ => Err(StoreError::NotFound),
            }
        })
    }

    fn replace(&self, user: Uuid, id: Uuid, input: ItineraryInput) -> StoreFuture<'_, Itinerary> {
        Box::pin(async move {
            let mut inner = self.lock();
            let created_at = match inner.itineraries.get(&id) {
                Some((owner, it)) if *owner == user => it.created_at,
                _ => return Err(StoreError::NotFound),
            };
            let itinerary = Itinerary {
                id,
                input: inner.own_conversation(user, input),
                created_at,
                updated_at: inner.tick(),
            };
            inner.itineraries.insert(id, (user, itinerary.clone()));
            Ok(itinerary)
        })
    }

    fn delete(&self, user: Uuid, id: Uuid) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            let mut inner = self.lock();
            match inner.itineraries.get(&id) {
                Some((owner, _)) if *owner == user => {
                    inner.itineraries.remove(&id);
                    Ok(())
                }
                _ => Err(StoreError::NotFound),
            }
        })
    }
}
