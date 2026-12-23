//! Where saved itineraries live. `PgItineraryStore` in production, `InMemoryItineraryStore`
//! in tests (injected with `AppState::with_itineraries`, so tests reach no network).

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    pin::Pin,
    sync::Mutex,
};

use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::Value;
use uuid::Uuid;

use super::model::{Editor, Itinerary, ItineraryInput, LIST_MAX, Summary};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// No itinerary with this id, or it belongs to someone else: the caller cannot tell which.
    NotFound,
    /// Section 4.5: `expected_version` is not the stored version; nothing was written. The
    /// itinerary as stored now.
    Conflict(Box<Itinerary>),
    /// The account has no `profiles` row to attach an itinerary to.
    ProfileNotFound,
    /// `trip_id` is not a trip the caller is a member of (section 3.2 "Lưu vào nhóm").
    TripNotFound,
    /// Another request of the same caller stored this `Idempotency-Key` first (a race): read it
    /// again with `find_by_key`.
    KeyTaken,
    /// The database's own checks refused values the api had accepted. It is still the client's
    /// input, so it is answered as `validation`.
    Rejected,
    /// No database configured, or it cannot be reached.
    Unavailable,
    Internal(String),
}

pub type StoreResult<T> = Result<T, StoreError>;
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = StoreResult<T>> + Send + 'a>>;

/// The `Idempotency-Key` of a save (contract section 4.2) and what it was sent with: the request
/// body as JSON, compared whole (field order does not matter in a `Value`).
#[derive(Debug, Clone, PartialEq)]
pub struct SaveKey {
    pub key: String,
    pub fingerprint: Value,
}

/// Every call acts as `user`. Writes touch only that user's own itineraries; reads also see the
/// itineraries saved into a trip `user` is a member of.
pub trait ItineraryStore: Send + Sync {
    /// With `key`, the key is kept with the itinerary; one the caller already holds is
    /// `KeyTaken`.
    fn create(
        &self,
        user: Uuid,
        input: ItineraryInput,
        key: Option<SaveKey>,
    ) -> StoreFuture<'_, Itinerary>;
    /// The caller's itinerary saved with `key`, and the body it was saved with.
    fn find_by_key(&self, user: Uuid, key: &str) -> StoreFuture<'_, Option<(Uuid, Value)>>;
    /// The caller's itineraries, last saved first, at most `LIST_MAX`.
    fn list(&self, user: Uuid) -> StoreFuture<'_, Vec<Summary>>;
    /// The itineraries saved into `trip`, last saved first, at most `LIST_MAX`; none when the
    /// caller is not a member.
    fn list_trip(&self, user: Uuid, trip: Uuid) -> StoreFuture<'_, Vec<Summary>>;
    /// The caller's own, or one saved into a trip the caller is a member of.
    fn get(&self, user: Uuid, id: Uuid) -> StoreFuture<'_, Itinerary>;
    /// Replaces the whole itinerary as its saver or a member of its trip (section 4.5);
    /// `created_at`, the saver and, for a member, the conversation stay. `version` goes up by
    /// one and `user` becomes `updated_by`. With `expected_version`, a stored version that differs
    /// is `Conflict`, decided in the same atomic step as the write.
    fn replace(
        &self,
        user: Uuid,
        id: Uuid,
        input: ItineraryInput,
        expected_version: Option<i64>,
    ) -> StoreFuture<'_, Itinerary>;
    /// Only the saver (section 4.6).
    fn delete(&self, user: Uuid, id: Uuid) -> StoreFuture<'_, ()>;
    /// `pinnedIds` of the latest `selection` message of `conversation` (contract section 3.2
    /// "Điểm đã ghim"); none when it has no such message or is not the caller's.
    fn pinned_ids(&self, user: Uuid, conversation: Uuid) -> StoreFuture<'_, Vec<String>>;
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
    /// `profiles.display_name` of the accounts that set one.
    names: HashMap<Uuid, String>,
    /// Conversations and their owners, for `conversation_id`.
    conversations: HashMap<Uuid, Uuid>,
    /// The `pinnedIds` of each conversation's latest `selection` message (contract section 3.2
    /// "Điểm đã ghim"), as `agent_messages` holds them.
    pins: HashMap<Uuid, Vec<String>>,
    /// Members of each trip, as `trip_members` holds them.
    trip_members: HashMap<Uuid, HashSet<Uuid>>,
    itineraries: HashMap<Uuid, (Uuid, Itinerary)>,
    /// `(user, Idempotency-Key)` → the itinerary and its body; removed with the itinerary.
    keys: HashMap<(Uuid, String), (Uuid, Value)>,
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
        // Read for the pins on Save only, never stored (contract section 3.2).
        input.day_conversations.clear();
        input
    }

    fn is_member(&self, user: Uuid, trip: Uuid) -> bool {
        self.trip_members
            .get(&trip)
            .is_some_and(|members| members.contains(&user))
    }

    /// The insert and update policies: only into a trip the caller is in.
    fn may_save(&self, user: Uuid, input: &ItineraryInput) -> StoreResult<()> {
        match input.trip_id {
            Some(trip) if !self.is_member(user, trip) => Err(StoreError::TripNotFound),
            _ => Ok(()),
        }
    }

    /// The select policies: the author, or a member of the trip it is saved into. The update
    /// policies say the same since members edit together (section 4.5).
    fn may_read(&self, user: Uuid, author: Uuid, it: &Itinerary) -> bool {
        author == user || it.input.trip_id.is_some_and(|t| self.is_member(user, t))
    }

    fn editor(&self, user: Uuid) -> Editor {
        Editor {
            user_id: user,
            display_name: self.names.get(&user).cloned(),
        }
    }
}

fn summary(it: &Itinerary) -> Summary {
    Summary {
        id: it.id,
        title: it.input.title.clone(),
        source: it.input.source,
        day: it.input.request.day.clone(),
        start: it.input.request.start.clone(),
        end: it.input.request.end.clone(),
        people: it.input.request.people,
        day_count: i64::try_from(it.input.day_count).unwrap_or(i64::MAX),
        stop_count: i64::try_from(it.input.stops.len()).unwrap_or(i64::MAX),
        trip_id: it.input.trip_id,
        updated_at: it.updated_at,
    }
}

fn newest_first(mut list: Vec<Summary>) -> Vec<Summary> {
    list.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
    list.truncate(usize::try_from(LIST_MAX).unwrap_or(usize::MAX));
    list
}

impl InMemoryItineraryStore {
    /// Registers an account the way sign-up creates its `profiles` row.
    pub fn insert_account(&self, user: Uuid) {
        self.lock().accounts.insert(user);
    }

    /// Sets the `display_name` of an account, which `updatedBy` shows (section 3.1).
    pub fn insert_name(&self, user: Uuid, name: &str) {
        self.lock().names.insert(user, name.to_string());
    }

    /// Registers `user` as a member of `trip`, as `trip_members` would hold it.
    pub fn insert_trip_member(&self, trip: Uuid, user: Uuid) {
        self.lock()
            .trip_members
            .entry(trip)
            .or_default()
            .insert(user);
    }

    /// Registers an agent conversation of `user`.
    pub fn insert_conversation(&self, user: Uuid, conversation: Uuid) {
        self.lock().conversations.insert(conversation, user);
    }

    /// Records a `selection` message in `conversation` with these `pinnedIds`; it becomes the
    /// conversation's latest one.
    pub fn insert_selection(&self, conversation: Uuid, pinned: &[&str]) {
        self.lock().pins.insert(
            conversation,
            pinned.iter().map(|id| (*id).to_string()).collect(),
        );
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
    fn create(
        &self,
        user: Uuid,
        input: ItineraryInput,
        key: Option<SaveKey>,
    ) -> StoreFuture<'_, Itinerary> {
        Box::pin(async move {
            let mut inner = self.lock();
            if !inner.accounts.contains(&user) {
                return Err(StoreError::ProfileNotFound);
            }
            inner.may_save(user, &input)?;
            if let Some(k) = &key
                && inner.keys.contains_key(&(user, k.key.clone()))
            {
                return Err(StoreError::KeyTaken);
            }
            let now = inner.tick();
            let itinerary = Itinerary {
                id: Uuid::new_v4(),
                author: user,
                input: inner.own_conversation(user, input),
                version: 1,
                updated_by: Some(inner.editor(user)),
                created_at: now,
                updated_at: now,
            };
            inner
                .itineraries
                .insert(itinerary.id, (user, itinerary.clone()));
            if let Some(k) = key {
                inner
                    .keys
                    .insert((user, k.key), (itinerary.id, k.fingerprint));
            }
            Ok(itinerary)
        })
    }

    fn find_by_key(&self, user: Uuid, key: &str) -> StoreFuture<'_, Option<(Uuid, Value)>> {
        let found = self.lock().keys.get(&(user, key.to_string())).cloned();
        Box::pin(async move { Ok(found) })
    }

    fn list(&self, user: Uuid) -> StoreFuture<'_, Vec<Summary>> {
        Box::pin(async move {
            let inner = self.lock();
            Ok(newest_first(
                inner
                    .itineraries
                    .values()
                    .filter(|(owner, _)| *owner == user)
                    .map(|(_, it)| summary(it))
                    .collect(),
            ))
        })
    }

    fn list_trip(&self, user: Uuid, trip: Uuid) -> StoreFuture<'_, Vec<Summary>> {
        Box::pin(async move {
            let inner = self.lock();
            if !inner.is_member(user, trip) {
                return Ok(Vec::new());
            }
            Ok(newest_first(
                inner
                    .itineraries
                    .values()
                    .filter(|(_, it)| it.input.trip_id == Some(trip))
                    .map(|(_, it)| summary(it))
                    .collect(),
            ))
        })
    }

    fn get(&self, user: Uuid, id: Uuid) -> StoreFuture<'_, Itinerary> {
        Box::pin(async move {
            let inner = self.lock();
            match inner.itineraries.get(&id) {
                Some((owner, it)) if inner.may_read(user, *owner, it) => Ok(it.clone()),
                _ => Err(StoreError::NotFound),
            }
        })
    }

    fn replace(
        &self,
        user: Uuid,
        id: Uuid,
        input: ItineraryInput,
        expected_version: Option<i64>,
    ) -> StoreFuture<'_, Itinerary> {
        Box::pin(async move {
            let mut inner = self.lock();
            let (owner, current) = match inner.itineraries.get(&id) {
                Some((owner, it)) if inner.may_read(user, *owner, it) => (*owner, it.clone()),
                _ => return Err(StoreError::NotFound),
            };
            // The trigger of `*_pa5_scope.sql`: only the saver moves it to another trip.
            if owner != user && input.trip_id != current.input.trip_id {
                return Err(StoreError::TripNotFound);
            }
            // Section 4.5: no version on a group itinerary is a conflict too, since the server
            // cannot tell which copy the caller read.
            let stale = match expected_version {
                Some(v) => v != current.version,
                None => current.input.trip_id.is_some(),
            };
            if stale {
                return Err(StoreError::Conflict(Box::new(current)));
            }
            inner.may_save(user, &input)?;
            let input = if owner == user {
                inner.own_conversation(user, input)
            } else {
                ItineraryInput {
                    conversation_id: current.input.conversation_id,
                    day_conversations: Vec::new(),
                    ..input
                }
            };
            let itinerary = Itinerary {
                id,
                author: owner,
                input,
                version: current.version.saturating_add(1),
                updated_by: Some(inner.editor(user)),
                created_at: current.created_at,
                updated_at: inner.tick(),
            };
            inner.itineraries.insert(id, (owner, itinerary.clone()));
            Ok(itinerary)
        })
    }

    fn pinned_ids(&self, user: Uuid, conversation: Uuid) -> StoreFuture<'_, Vec<String>> {
        let inner = self.lock();
        let pins = if inner.conversations.get(&conversation) == Some(&user) {
            inner.pins.get(&conversation).cloned().unwrap_or_default()
        } else {
            Vec::new()
        };
        Box::pin(async move { Ok(pins) })
    }

    fn delete(&self, user: Uuid, id: Uuid) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            let mut inner = self.lock();
            match inner.itineraries.get(&id) {
                Some((owner, _)) if *owner == user => {
                    inner.itineraries.remove(&id);
                    inner.keys.retain(|_, (kept, _)| *kept != id);
                    Ok(())
                }
                _ => Err(StoreError::NotFound),
            }
        })
    }
}
