//! Where companion settings, blocks and reports live. `PgCompanionStore` in production,
//! `InMemoryCompanionStore` in tests (injected with `AppState::with_companions`, so tests reach
//! no network).

use std::{collections::HashMap, future::Future, pin::Pin, sync::Mutex};

use chrono::{DateTime, Duration, TimeZone, Utc};
use uuid::Uuid;

use super::model::{
    BLOCKS_MAX, Block, CANDIDATES_MAX, Candidate, Lookup, Report, ReportInput, Standing, Traits,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// `PUT /me/companion` before the caller saved a travel profile.
    TravelProfileNotFound,
    /// The `{userId}` account, or the caller's own, has no `profiles` row.
    ProfileNotFound,
    /// No database configured, or it cannot be reached.
    Unavailable,
    Internal(String),
}

pub type StoreResult<T> = Result<T, StoreError>;
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = StoreResult<T>> + Send + 'a>>;

/// Every call acts as `user`: writes only ever touch that user's own rows, and other users'
/// travel profiles are read only as `private.companion_candidates()` returns them.
pub trait CompanionStore: Send + Sync {
    /// Sets the caller's `is_public`; `TravelProfileNotFound` without a travel profile.
    fn set_public(&self, user: Uuid, is_public: bool) -> StoreFuture<'_, bool>;
    /// The caller's standing and, when public, the candidates (section 4.2).
    fn lookup(&self, user: Uuid) -> StoreFuture<'_, Lookup>;
    /// Whom the caller blocked, newest first, at most `BLOCKS_MAX`.
    fn blocks(&self, user: Uuid) -> StoreFuture<'_, Vec<Block>>;
    /// Blocking again keeps `blocked_at`.
    fn block(&self, user: Uuid, target: Uuid) -> StoreFuture<'_, Block>;
    /// Unblocking someone not blocked is not an error.
    fn unblock(&self, user: Uuid, target: Uuid) -> StoreFuture<'_, ()>;
    /// Files or replaces the caller's report about `target`.
    fn report(&self, user: Uuid, target: Uuid, input: ReportInput) -> StoreFuture<'_, Report>;
}

#[derive(Debug, Clone)]
struct Account {
    display_name: String,
    bio: Option<String>,
}

/// A travel profile as stored: codes as text, like the table.
#[derive(Debug, Clone)]
struct StoredProfile {
    interests: Vec<String>,
    pace: Option<String>,
    daily_budget: Option<String>,
    free_times: Vec<String>,
    is_public: bool,
    updated_at: DateTime<Utc>,
}

impl StoredProfile {
    fn traits(&self) -> Traits {
        Traits::from_codes(
            &self.interests,
            self.pace.as_deref(),
            self.daily_budget.as_deref(),
            &self.free_times,
        )
    }
}

/// Companions kept in memory, for tests. Follows the rules of
/// `supabase/migrations/*_create_companions.sql`, `companion_candidates()` included.
#[derive(Default)]
pub struct InMemoryCompanionStore {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// Accounts that have a `profiles` row.
    accounts: HashMap<Uuid, Account>,
    profiles: HashMap<Uuid, StoredProfile>,
    /// (blocker, blocked) → when.
    blocks: HashMap<(Uuid, Uuid), DateTime<Utc>>,
    /// (reporter, reported) → the report.
    reports: HashMap<(Uuid, Uuid), Report>,
    /// Each write is one millisecond after the previous one, so times always move.
    clock: i64,
}

impl Inner {
    fn tick(&mut self) -> DateTime<Utc> {
        self.clock += 1;
        Utc.timestamp_opt(1_797_552_000, 0) // 2026-12-18T00:00:00Z
            .single()
            .unwrap_or_default()
            + Duration::milliseconds(self.clock)
    }

    fn blocked_either_way(&self, a: Uuid, b: Uuid) -> bool {
        self.blocks.contains_key(&(a, b)) || self.blocks.contains_key(&(b, a))
    }

    fn both_accounts(&self, user: Uuid, target: Uuid) -> StoreResult<&Account> {
        if !self.accounts.contains_key(&user) {
            return Err(StoreError::ProfileNotFound);
        }
        self.accounts
            .get(&target)
            .ok_or(StoreError::ProfileNotFound)
    }

    fn block_of(&self, user: Uuid, target: Uuid) -> Option<Block> {
        let at = self.blocks.get(&(user, target))?;
        Some(Block {
            user_id: target,
            display_name: self.accounts.get(&target)?.display_name.clone(),
            blocked_at: *at,
        })
    }
}

impl InMemoryCompanionStore {
    /// Registers an account the way sign-up creates its `profiles` row.
    pub fn insert_account(&self, user: Uuid, display_name: &str, bio: Option<&str>) {
        self.lock().accounts.insert(
            user,
            Account {
                display_name: display_name.to_string(),
                bio: bio.map(str::to_string),
            },
        );
    }

    /// Saves a travel profile the way `PUT /me/travel-profile` does; not public.
    pub fn insert_travel_profile(
        &self,
        user: Uuid,
        interests: &[&str],
        pace: Option<&str>,
        daily_budget: Option<&str>,
        free_times: &[&str],
    ) {
        let mut inner = self.lock();
        let updated_at = inner.tick();
        let owned = |list: &[&str]| list.iter().map(|s| s.to_string()).collect();
        inner.profiles.insert(
            user,
            StoredProfile {
                interests: owned(interests),
                pace: pace.map(str::to_string),
                daily_budget: daily_budget.map(str::to_string),
                free_times: owned(free_times),
                is_public: false,
                updated_at,
            },
        );
    }

    /// The stored report, as an admin would read it (F9).
    pub fn report_of(&self, reporter: Uuid, reported: Uuid) -> Option<Report> {
        self.lock().reports.get(&(reporter, reported)).cloned()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl CompanionStore for InMemoryCompanionStore {
    fn set_public(&self, user: Uuid, is_public: bool) -> StoreFuture<'_, bool> {
        Box::pin(async move {
            let mut inner = self.lock();
            let profile = inner
                .profiles
                .get_mut(&user)
                .ok_or(StoreError::TravelProfileNotFound)?;
            // Like `travel_profiles_touch_updated_at`: visibility is not a save of the profile.
            profile.is_public = is_public;
            Ok(is_public)
        })
    }

    fn lookup(&self, user: Uuid) -> StoreFuture<'_, Lookup> {
        Box::pin(async move {
            let inner = self.lock();
            let standing = match inner.profiles.get(&user) {
                None => Standing::NoTravelProfile,
                Some(p) if !p.is_public => Standing::NotPublic,
                Some(p) => Standing::Public(p.traits()),
            };
            if !matches!(standing, Standing::Public(_)) {
                return Ok(Lookup {
                    standing,
                    candidates: Vec::new(),
                });
            }
            let mut rows: Vec<(DateTime<Utc>, Uuid, Candidate)> = inner
                .profiles
                .iter()
                .filter(|(id, p)| p.is_public && **id != user)
                .filter(|(id, _)| !inner.blocked_either_way(user, **id))
                .filter_map(|(id, p)| {
                    let account = inner.accounts.get(id)?;
                    Some((
                        p.updated_at,
                        *id,
                        Candidate {
                            user_id: *id,
                            display_name: account.display_name.clone(),
                            bio: account.bio.clone(),
                            avatar_path: None,
                            traits: p.traits(),
                        },
                    ))
                })
                .collect();
            rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            rows.truncate(CANDIDATES_MAX);
            Ok(Lookup {
                standing,
                candidates: rows.into_iter().map(|(_, _, c)| c).collect(),
            })
        })
    }

    fn blocks(&self, user: Uuid) -> StoreFuture<'_, Vec<Block>> {
        Box::pin(async move {
            let inner = self.lock();
            let mut list: Vec<Block> = inner
                .blocks
                .keys()
                .filter(|(blocker, _)| *blocker == user)
                .filter_map(|(_, blocked)| inner.block_of(user, *blocked))
                .collect();
            list.sort_by(|a, b| {
                b.blocked_at
                    .cmp(&a.blocked_at)
                    .then(a.user_id.cmp(&b.user_id))
            });
            list.truncate(usize::try_from(BLOCKS_MAX).unwrap_or(usize::MAX));
            Ok(list)
        })
    }

    fn block(&self, user: Uuid, target: Uuid) -> StoreFuture<'_, Block> {
        Box::pin(async move {
            let mut inner = self.lock();
            inner.both_accounts(user, target)?;
            let now = inner.tick();
            inner.blocks.entry((user, target)).or_insert(now);
            inner
                .block_of(user, target)
                .ok_or_else(|| StoreError::Internal("the block just written is gone".into()))
        })
    }

    fn unblock(&self, user: Uuid, target: Uuid) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            self.lock().blocks.remove(&(user, target));
            Ok(())
        })
    }

    fn report(&self, user: Uuid, target: Uuid, input: ReportInput) -> StoreFuture<'_, Report> {
        Box::pin(async move {
            let mut inner = self.lock();
            inner.both_accounts(user, target)?;
            let report = Report {
                user_id: target,
                reason: input.reason,
                detail: input.detail,
                updated_at: inner.tick(),
            };
            inner.reports.insert((user, target), report.clone());
            Ok(report)
        })
    }
}
