//! Where the notebook lives. `PgNotebookStore` in production, `InMemoryNotebookStore` in tests
//! (injected with `AppState::with_notebook`, so tests reach no network). Place existence is
//! not the store's business: the handler checks it against `AppState::places` first.

use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::Mutex,
};

use chrono::{DateTime, Duration, TimeZone, Utc};
use uuid::Uuid;

use super::model::{
    NOTEBOOK_MAX, Notebook, PlaceReviews, PublicReview, REVIEWS_SHOWN, Review, ReviewInput,
    SavedPlace, Visit,
};
use crate::posts::model::Author;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// A review for a place the caller has not checked in at.
    CheckinRequired,
    /// The account has no `profiles` row to attach the notebook to.
    ProfileNotFound,
    /// No database configured, or it cannot be reached.
    Unavailable,
    Internal(String),
}

pub type StoreResult<T> = Result<T, StoreError>;
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = StoreResult<T>> + Send + 'a>>;

/// Every write acts as `user` and only ever touches that user's own rows.
pub trait NotebookStore: Send + Sync {
    /// The caller's saved places and visits, newest first, at most `NOTEBOOK_MAX` each.
    fn notebook(&self, user: Uuid) -> StoreFuture<'_, Notebook>;
    /// Saving a saved place again keeps its `saved_at`.
    fn save(&self, user: Uuid, place_id: String) -> StoreFuture<'_, ()>;
    /// Removing a place that is not saved is not an error.
    fn unsave(&self, user: Uuid, place_id: String) -> StoreFuture<'_, ()>;
    /// The first check-in sets `visited_at`; a later one only replaces the note.
    fn check_in(
        &self,
        user: Uuid,
        place_id: String,
        note: Option<String>,
    ) -> StoreFuture<'_, Visit>;
    /// Writes or rewrites the caller's review; `CheckinRequired` without a visit.
    fn review(&self, user: Uuid, place_id: String, input: ReviewInput) -> StoreFuture<'_, Review>;
    /// Anyone's reviews of a place; `viewer` is `None` for a guest.
    fn place_reviews(
        &self,
        viewer: Option<Uuid>,
        place_id: String,
    ) -> StoreFuture<'_, PlaceReviews>;
}

/// The notebook kept in memory, for tests. Follows the rules of
/// `supabase/migrations/*_create_notebook.sql`.
#[derive(Default)]
pub struct InMemoryNotebookStore {
    inner: Mutex<Inner>,
}

type Key = (Uuid, String);

#[derive(Default)]
struct Inner {
    /// Accounts that have a `profiles` row, with their display name.
    accounts: HashMap<Uuid, String>,
    saved: HashMap<Key, DateTime<Utc>>,
    visits: HashMap<Key, (DateTime<Utc>, Option<String>)>,
    reviews: HashMap<Key, Review>,
    /// Each write is one millisecond after the previous one, so times always move.
    clock: i64,
}

impl Inner {
    fn tick(&mut self) -> DateTime<Utc> {
        self.clock += 1;
        Utc.timestamp_opt(1_796_947_200, 0) // 2026-12-11T00:00:00Z
            .single()
            .unwrap_or_default()
            + Duration::milliseconds(self.clock)
    }

    fn has_account(&self, user: Uuid) -> StoreResult<()> {
        if self.accounts.contains_key(&user) {
            Ok(())
        } else {
            Err(StoreError::ProfileNotFound)
        }
    }

    fn visit(&self, key: &Key) -> Option<Visit> {
        self.visits.get(key).map(|(visited_at, note)| Visit {
            place_id: key.1.clone(),
            visited_at: *visited_at,
            note: note.clone(),
            review: self.reviews.get(key).cloned(),
        })
    }
}

fn newest_first<T>(list: &mut Vec<T>, at: impl Fn(&T) -> (DateTime<Utc>, String), max: i64) {
    list.sort_by_key(|x| std::cmp::Reverse(at(x)));
    list.truncate(usize::try_from(max).unwrap_or(usize::MAX));
}

impl InMemoryNotebookStore {
    /// Registers an account the way sign-up creates its `profiles` row.
    pub fn insert_account(&self, user: Uuid, display_name: &str) {
        self.lock().accounts.insert(user, display_name.to_string());
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl NotebookStore for InMemoryNotebookStore {
    fn notebook(&self, user: Uuid) -> StoreFuture<'_, Notebook> {
        Box::pin(async move {
            let inner = self.lock();
            let mut saved: Vec<SavedPlace> = inner
                .saved
                .iter()
                .filter(|((owner, _), _)| *owner == user)
                .map(|((_, place_id), saved_at)| SavedPlace {
                    place_id: place_id.clone(),
                    saved_at: *saved_at,
                })
                .collect();
            newest_first(
                &mut saved,
                |s| (s.saved_at, s.place_id.clone()),
                NOTEBOOK_MAX,
            );
            let mut visits: Vec<Visit> = inner
                .visits
                .keys()
                .filter(|(owner, _)| *owner == user)
                .filter_map(|key| inner.visit(key))
                .collect();
            newest_first(
                &mut visits,
                |v| (v.visited_at, v.place_id.clone()),
                NOTEBOOK_MAX,
            );
            Ok(Notebook { saved, visits })
        })
    }

    fn save(&self, user: Uuid, place_id: String) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            let mut inner = self.lock();
            inner.has_account(user)?;
            let now = inner.tick();
            inner.saved.entry((user, place_id)).or_insert(now);
            Ok(())
        })
    }

    fn unsave(&self, user: Uuid, place_id: String) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            self.lock().saved.remove(&(user, place_id));
            Ok(())
        })
    }

    fn check_in(
        &self,
        user: Uuid,
        place_id: String,
        note: Option<String>,
    ) -> StoreFuture<'_, Visit> {
        Box::pin(async move {
            let mut inner = self.lock();
            inner.has_account(user)?;
            let now = inner.tick();
            let key = (user, place_id);
            let visited_at = inner.visits.get(&key).map_or(now, |(at, _)| *at);
            inner.visits.insert(key.clone(), (visited_at, note));
            inner
                .visit(&key)
                .ok_or_else(|| StoreError::Internal("the visit just written is gone".into()))
        })
    }

    fn review(&self, user: Uuid, place_id: String, input: ReviewInput) -> StoreFuture<'_, Review> {
        Box::pin(async move {
            let mut inner = self.lock();
            let key = (user, place_id);
            if !inner.visits.contains_key(&key) {
                return Err(StoreError::CheckinRequired);
            }
            let review = Review {
                rating: input.rating,
                body: input.body,
                updated_at: inner.tick(),
            };
            inner.reviews.insert(key, review.clone());
            Ok(review)
        })
    }

    fn place_reviews(
        &self,
        _viewer: Option<Uuid>,
        place_id: String,
    ) -> StoreFuture<'_, PlaceReviews> {
        Box::pin(async move {
            let inner = self.lock();
            let mut all: Vec<(Uuid, &Review)> = inner
                .reviews
                .iter()
                .filter(|((_, place), _)| *place == place_id)
                .map(|((user, _), review)| (*user, review))
                .collect();
            let count = i64::try_from(all.len()).unwrap_or(i64::MAX);
            let rating_sum = all.iter().map(|(_, r)| i64::from(r.rating)).sum();
            all.sort_by_key(|(user, r)| std::cmp::Reverse((r.updated_at, *user)));
            all.truncate(usize::try_from(REVIEWS_SHOWN).unwrap_or(usize::MAX));
            let latest = all
                .into_iter()
                .map(|(user, review)| PublicReview {
                    review: review.clone(),
                    author: Author {
                        id: user,
                        display_name: inner.accounts.get(&user).cloned().unwrap_or_default(),
                        avatar_path: None,
                        is_verified_business: false,
                    },
                })
                .collect();
            Ok(PlaceReviews {
                count,
                rating_sum,
                latest,
            })
        })
    }
}

