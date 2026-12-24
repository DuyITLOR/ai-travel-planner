//! Where companion settings, blocks and reports live. `PgCompanionStore` in production,
//! `InMemoryCompanionStore` in tests (injected with `AppState::with_companions`, so tests reach
//! no network).

use std::{cmp::Reverse, collections::HashMap, future::Future, pin::Pin, sync::Mutex};

use chrono::{DateTime, Duration, TimeZone, Utc};
use uuid::Uuid;

use super::model::{
    BLOCKS_MAX, Block, CANDIDATES_MAX, Candidate, Lookup, Report, ReportInput, ReportReason,
    ReportStatus, SEARCH_ROWS_MAX, Standing, Traits,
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
/// travel profiles are read only as `private.companion_candidates()` and
/// `private.search_companions()` return them.
pub trait CompanionStore: Send + Sync {
    /// Sets the caller's `is_public`; `TravelProfileNotFound` without a travel profile.
    fn set_public(&self, user: Uuid, is_public: bool) -> StoreFuture<'_, bool>;
    /// The caller's standing and, when public, the candidates (section 4.2).
    fn lookup(&self, user: Uuid) -> StoreFuture<'_, Lookup>;
    /// The caller's standing and, when public, the public users whose name has every word of `q`
    /// (section 4.6), at most `SEARCH_ROWS_MAX`, in the contract's order.
    fn search(&self, user: Uuid, q: String) -> StoreFuture<'_, Lookup>;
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
    /// `profiles.hidden_from_companions`: set only by an admin (docs/contract/admin.md 5.9, 5.10),
    /// on the account rather than the travel profile, so it also holds for a travel profile made
    /// later.
    hidden_from_companions: bool,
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

/// A report with what an admin did about it (`user_reports`, docs/contract/admin.md 5.8).
#[derive(Debug, Clone)]
struct StoredReport {
    id: Uuid,
    report: Report,
    created_at: DateTime<Utc>,
    status: ReportStatus,
    resolution_note: Option<String>,
    resolved_by: Option<Uuid>,
    resolved_at: Option<DateTime<Utc>>,
}

/// A report as the in-memory admin store reads it.
#[derive(Debug, Clone)]
pub struct ReportRecord {
    pub id: Uuid,
    pub reporter: Uuid,
    pub reported: Uuid,
    pub reason: ReportReason,
    pub detail: Option<String>,
    pub status: ReportStatus,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub resolution_note: Option<String>,
    pub resolved_by: Option<Uuid>,
    pub resolved_at: Option<DateTime<Utc>>,
    /// The reported user's travel profile is hidden by an admin.
    pub reported_hidden: bool,
}

/// Why an admin's handling of a report did not happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportRefusal {
    NotFound,
    /// The report is no longer `open`.
    AlreadyReviewed,
}

/// Companions kept in memory, for tests. Follows the rules of
/// `supabase/migrations/*_create_companions.sql`, `companion_candidates()` included, and of
/// `*_search_companions.sql`.
#[derive(Default)]
pub struct InMemoryCompanionStore {
    inner: Mutex<Inner>,
}

/// `private.fold_name()` for Vietnamese letters: lower case, no marks, `đ` as `d`, each run of
/// whitespace as one space. Postgres decomposes any letter; this table covers what the tests
/// need without a Unicode crate.
fn fold_name(text: &str) -> String {
    let letters: String = text
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ'
            | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => {
                'e'
            }
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ'
            | 'ở' | 'ỡ' | 'ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => {
                'u'
            }
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'đ' => 'd',
            other => other,
        })
        .collect();
    letters.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Default)]
struct Inner {
    /// Accounts that have a `profiles` row.
    accounts: HashMap<Uuid, Account>,
    profiles: HashMap<Uuid, StoredProfile>,
    /// (blocker, blocked) → when.
    blocks: HashMap<(Uuid, Uuid), DateTime<Utc>>,
    /// (reporter, reported) → the report.
    reports: HashMap<(Uuid, Uuid), StoredReport>,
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

    fn standing(&self, user: Uuid) -> Standing {
        match self.profiles.get(&user) {
            None => Standing::NoTravelProfile,
            Some(p) if !p.is_public => Standing::NotPublic,
            Some(p) => Standing::Public(p.traits()),
        }
    }

    /// Whom `user` may see, with when their travel profile was saved: the one visibility rule
    /// of suggestions and search. Empty unless `user` is public.
    fn visible_to(&self, user: Uuid) -> Vec<(DateTime<Utc>, Candidate)> {
        if !matches!(self.standing(user), Standing::Public(_)) {
            return Vec::new();
        }
        self.profiles
            .iter()
            .filter(|(id, p)| p.is_public && **id != user)
            .filter(|(id, _)| !self.blocked_either_way(user, **id))
            .filter_map(|(id, p)| {
                let account = self
                    .accounts
                    .get(id)
                    .filter(|a| !a.hidden_from_companions)?;
                Some((
                    p.updated_at,
                    Candidate {
                        user_id: *id,
                        display_name: account.display_name.clone(),
                        bio: account.bio.clone(),
                        avatar_path: None,
                        traits: p.traits(),
                    },
                ))
            })
            .collect()
    }

    fn record(&self, (reporter, reported): (Uuid, Uuid), r: &StoredReport) -> ReportRecord {
        ReportRecord {
            id: r.id,
            reporter,
            reported,
            reason: r.report.reason,
            detail: r.report.detail.clone(),
            status: r.status,
            created_at: r.created_at,
            updated_at: r.report.updated_at,
            resolution_note: r.resolution_note.clone(),
            resolved_by: r.resolved_by,
            resolved_at: r.resolved_at,
            reported_hidden: self
                .accounts
                .get(&reported)
                .is_some_and(|a| a.hidden_from_companions),
        }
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
                hidden_from_companions: false,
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
        self.lock()
            .reports
            .get(&(reporter, reported))
            .map(|r| r.report.clone())
    }

    /// Every report, for the in-memory admin store (docs/contract/admin.md 5.1, 5.8).
    pub fn report_records(&self) -> Vec<ReportRecord> {
        let inner = self.lock();
        inner
            .reports
            .iter()
            .map(|(key, r)| inner.record(*key, r))
            .collect()
    }

    /// Resolves or dismisses an open report in one lock; `hide` sets `hidden_from_companions` on
    /// the reported account (docs/contract/admin.md 5.9).
    pub fn review_report(
        &self,
        id: Uuid,
        admin: Uuid,
        status: ReportStatus,
        note: Option<String>,
        hide: bool,
    ) -> Result<ReportRecord, ReportRefusal> {
        let mut inner = self.lock();
        let now = inner.tick();
        let (key, report) = inner
            .reports
            .iter_mut()
            .find(|(_, r)| r.id == id)
            .ok_or(ReportRefusal::NotFound)?;
        if report.status != ReportStatus::Open {
            return Err(ReportRefusal::AlreadyReviewed);
        }
        report.status = status;
        report.resolution_note = note;
        report.resolved_by = Some(admin);
        report.resolved_at = Some(now);
        let key = *key;
        if hide && let Some(a) = inner.accounts.get_mut(&key.1) {
            a.hidden_from_companions = true;
        }
        let report = inner.reports.get(&key).ok_or(ReportRefusal::NotFound)?;
        Ok(inner.record(key, report))
    }

    /// Sets `hidden_from_companions` on an account (docs/contract/admin.md 5.10); `None` when the
    /// account has no `profiles` row. Reports are left as they are.
    pub fn set_hidden_from_companions(&self, user: Uuid, hidden: bool) -> Option<bool> {
        let mut inner = self.lock();
        let account = inner.accounts.get_mut(&user)?;
        account.hidden_from_companions = hidden;
        Some(hidden)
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
            let mut rows = inner.visible_to(user);
            rows.sort_by_key(|(updated_at, c)| (Reverse(*updated_at), c.user_id));
            rows.truncate(CANDIDATES_MAX);
            Ok(Lookup {
                standing: inner.standing(user),
                candidates: rows.into_iter().map(|(_, c)| c).collect(),
            })
        })
    }

    fn search(&self, user: Uuid, q: String) -> StoreFuture<'_, Lookup> {
        Box::pin(async move {
            let inner = self.lock();
            let phrase = fold_name(&q);
            let words: Vec<&str> = phrase.split_whitespace().collect();
            let mut rows: Vec<(String, Candidate)> = inner
                .visible_to(user)
                .into_iter()
                .map(|(_, c)| (fold_name(&c.display_name), c))
                .filter(|(name, _)| !words.is_empty() && words.iter().all(|w| name.contains(w)))
                .collect();
            rows.sort_by(|(a, x), (b, y)| {
                let key = |name: &str| Reverse(name.starts_with(&phrase));
                (key(a), a, x.user_id).cmp(&(key(b), b, y.user_id))
            });
            rows.truncate(SEARCH_ROWS_MAX);
            Ok(Lookup {
                standing: inner.standing(user),
                candidates: rows.into_iter().map(|(_, c)| c).collect(),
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
            let now = inner.tick();
            let report = Report {
                user_id: target,
                reason: input.reason,
                detail: input.detail,
                updated_at: now,
            };
            // Reporting again reopens a handled report (the trigger `user_reports_reopen`).
            let (id, created_at) = inner
                .reports
                .get(&(user, target))
                .map_or((Uuid::new_v4(), now), |r| (r.id, r.created_at));
            inner.reports.insert(
                (user, target),
                StoredReport {
                    id,
                    report: report.clone(),
                    created_at,
                    status: ReportStatus::Open,
                    resolution_note: None,
                    resolved_by: None,
                    resolved_at: None,
                },
            );
            Ok(report)
        })
    }
}
