//! Where admin reviews and business applications live. `PgAdminStore` in production,
//! `InMemoryAdminStore` in tests (injected with `AppState::with_admin`, so tests reach no
//! network). The in-memory store works on the same in-memory posts and companions the tests give
//! `AppState`, the way the Postgres one works on the same tables.

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};

use chrono::{DateTime, Duration, SecondsFormat, TimeZone, Utc};
use uuid::Uuid;

use super::model::{
    AdminApplication, AdminPlaceReport, AdminPost, AdminReport, Application, BUSINESSES_MAX,
    Business, BusinessFlag, CompanionVisibility, Decision, LIST_MAX, NewApplication,
    NewPlaceReport, Overview, PlaceReport, PlaceReportReason, PlaceReportReview, ReportReview,
    Review,
};
use crate::{
    companions::{
        model::ReportStatus,
        store::{InMemoryCompanionStore, ReportRecord, ReportRefusal},
    },
    posts::{
        memory::{InMemoryPostStore, ReviewRefusal, ReviewedPost},
        model::{Author, PlaceRef, Profile, ReviewStatus},
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// 5.3: no promo post with this id.
    PostNotFound,
    ApplicationNotFound,
    ReportNotFound,
    /// 4.2, 4.3: the caller has no `profiles` row; 5.7, 5.10: no account with this id.
    ProfileNotFound,
    /// 4.2: `placeId` names no place; 4.3: no place with this id.
    PlaceNotFound,
    /// The post, application or report is no longer waiting for a review.
    AlreadyReviewed,
    ApplicationPending,
    AlreadyVerifiedBusiness,
    /// No database configured, or it cannot be reached.
    Unavailable,
    Internal(String),
}

pub type StoreResult<T> = Result<T, StoreError>;
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = StoreResult<T>> + Send + 'a>>;

/// 5.2 `GET /admin/posts`.
#[derive(Debug, Clone)]
pub struct PostQuery {
    pub status: ReviewStatus,
    /// Only posts created strictly before this instant (RFC 3339, UTC, microseconds).
    pub before: Option<String>,
    /// How many posts to return at most; the handler asks for one more than a page.
    pub limit: u32,
}

/// The caller of every `admin` method has been checked with `is_admin` by the handler (or with
/// `can_observe` for the read-only endpoints, every `GET /admin/*` of admin.md section 5); the
/// `user` of `my_application`, `apply` and `report_place` is the caller and only ever acts for themselves.
pub trait AdminStore: Send + Sync {
    /// `false` also when the account has no `profiles` row (section 2 step 2).
    fn is_admin(&self, user: Uuid) -> StoreFuture<'_, bool>;
    /// Section 2 step 2 for every `GET /admin/*`: an admin or an observer. `false` also when the account has
    /// no `profiles` row. A store that knows no observers answers for its admins only.
    fn can_observe(&self, user: Uuid) -> StoreFuture<'_, bool> {
        self.is_admin(user)
    }
    /// 4.1: the caller's newest application.
    fn my_application(&self, user: Uuid) -> StoreFuture<'_, Option<Application>>;
    /// 4.2.
    fn apply(&self, user: Uuid, application: NewApplication) -> StoreFuture<'_, Application>;
    /// 5.1.
    fn overview(&self) -> StoreFuture<'_, Overview>;
    /// 5.2: promo posts, newest first; `likedByMe` is the admin's.
    fn posts(&self, admin: Uuid, query: PostQuery) -> StoreFuture<'_, Vec<AdminPost>>;
    /// 5.3.
    fn review_post(&self, admin: Uuid, post_id: Uuid, review: Review)
    -> StoreFuture<'_, AdminPost>;
    /// 5.4.
    fn applications(&self, status: ReviewStatus) -> StoreFuture<'_, Vec<AdminApplication>>;
    /// 5.5: an approval makes the applicant a verified business in the same atomic step.
    fn review_application(
        &self,
        admin: Uuid,
        application_id: Uuid,
        review: Review,
    ) -> StoreFuture<'_, AdminApplication>;
    /// 5.6: by name then id, at most `BUSINESSES_MAX`.
    fn businesses(&self) -> StoreFuture<'_, Vec<Business>>;
    /// 5.7.
    fn set_business(&self, user: Uuid, verified: bool) -> StoreFuture<'_, BusinessFlag>;
    /// 5.10: sets `hidden_from_companions`; no report changes.
    fn set_companion_visibility(
        &self,
        user: Uuid,
        hidden: bool,
    ) -> StoreFuture<'_, CompanionVisibility>;
    /// 5.8.
    fn reports(&self, status: ReportStatus) -> StoreFuture<'_, Vec<AdminReport>>;
    /// 5.9.
    fn review_report(
        &self,
        admin: Uuid,
        report_id: Uuid,
        review: ReportReview,
    ) -> StoreFuture<'_, AdminReport>;
    /// 4.3: updates the caller's open report of the same place and reason, or adds one.
    fn report_place(
        &self,
        user: Uuid,
        place_id: String,
        report: NewPlaceReport,
    ) -> StoreFuture<'_, PlaceReport>;
    /// 5.11.
    fn place_reports(&self, status: ReportStatus) -> StoreFuture<'_, Vec<AdminPlaceReport>>;
    /// 5.11 with `?conversationId=`: the reports filed from that conversation's itineraries, of
    /// `status` or of every status when `None`. A store without the link has none.
    fn conversation_place_reports(
        &self,
        _conversation: Uuid,
        _status: Option<ReportStatus>,
    ) -> StoreFuture<'_, Vec<AdminPlaceReport>> {
        ready(Ok(Vec::new()))
    }
    /// 5.12: only the report changes, never the place.
    fn review_place_report(
        &self,
        admin: Uuid,
        report_id: Uuid,
        review: PlaceReportReview,
    ) -> StoreFuture<'_, AdminPlaceReport>;
}

// ---------- in memory ----------

#[derive(Debug, Clone)]
struct StoredApplication {
    id: Uuid,
    user: Uuid,
    status: ReviewStatus,
    business_name: String,
    contact: String,
    detail: Option<String>,
    place_id: Option<String>,
    review_note: Option<String>,
    reviewed_by: Option<Uuid>,
    reviewed_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
struct StoredPlaceReport {
    id: Uuid,
    place_id: String,
    reporter: Uuid,
    reason: PlaceReportReason,
    detail: Option<String>,
    itinerary_id: Option<Uuid>,
    conversation_id: Option<Uuid>,
    status: ReportStatus,
    resolution_note: Option<String>,
    resolved_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Default)]
struct Inner {
    applications: Vec<StoredApplication>,
    place_reports: Vec<StoredPlaceReport>,
    /// Each write is one microsecond after the previous one, so order is deterministic.
    clock: i64,
}

impl Inner {
    fn tick(&mut self) -> DateTime<Utc> {
        self.clock += 1;
        Utc.with_ymd_and_hms(2026, 12, 22, 0, 0, 0)
            .single()
            .unwrap_or_default()
            + Duration::microseconds(self.clock)
    }
}

/// Admin data kept in memory, for tests. Follows `supabase/migrations/*_create_admin.sql`.
pub struct InMemoryAdminStore {
    posts: Arc<InMemoryPostStore>,
    companions: Arc<InMemoryCompanionStore>,
    inner: Mutex<Inner>,
}

fn time(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Micros, true)
}

fn ready<'a, T: Send + 'a>(r: StoreResult<T>) -> StoreFuture<'a, T> {
    Box::pin(std::future::ready(r))
}

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn application(a: &StoredApplication) -> Application {
    Application {
        id: a.id,
        status: a.status,
        business_name: a.business_name.clone(),
        contact: a.contact.clone(),
        detail: a.detail.clone(),
        place_id: a.place_id.clone(),
        review_note: a.review_note.clone(),
        reviewed_at: a.reviewed_at.map(time),
        created_at: time(a.created_at),
    }
}

fn place_report(r: &StoredPlaceReport) -> PlaceReport {
    PlaceReport {
        id: r.id,
        place_id: r.place_id.clone(),
        reason: r.reason,
        detail: r.detail.clone(),
        status: r.status.as_str().to_string(),
        created_at: time(r.created_at),
        updated_at: time(r.updated_at),
    }
}

fn admin_post(r: ReviewedPost) -> AdminPost {
    AdminPost {
        post: r.post,
        reviewed_at: r.reviewed_at,
        reviewed_by: r.reviewed_by,
    }
}

fn post_refusal(r: ReviewRefusal) -> StoreError {
    match r {
        ReviewRefusal::NotFound => StoreError::PostNotFound,
        ReviewRefusal::AlreadyReviewed => StoreError::AlreadyReviewed,
        ReviewRefusal::Internal(msg) => StoreError::Internal(msg),
    }
}

impl InMemoryAdminStore {
    /// Reviews, applications and reports act on `posts` (profiles, posts) and `companions`
    /// (reports, travel profiles): give `AppState` the same two stores.
    pub fn new(posts: Arc<InMemoryPostStore>, companions: Arc<InMemoryCompanionStore>) -> Self {
        Self {
            posts,
            companions,
            inner: Mutex::new(Inner::default()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn author(&self, id: Uuid) -> Option<Author> {
        self.posts.profile_of(id).as_ref().map(Profile::author)
    }

    fn admin_application(&self, a: &StoredApplication) -> StoreResult<AdminApplication> {
        Ok(AdminApplication {
            application: application(a),
            applicant: self
                .author(a.user)
                .ok_or_else(|| StoreError::Internal(format!("no profile {}", a.user)))?,
        })
    }

    fn admin_report(&self, r: &ReportRecord, all: &[ReportRecord]) -> Option<AdminReport> {
        Some(AdminReport {
            id: r.id,
            status: r.status.as_str().to_string(),
            reason: r.reason.as_str().to_string(),
            detail: r.detail.clone(),
            reporter: self.author(r.reporter)?,
            reported: self.author(r.reported)?,
            reported_hidden: r.reported_hidden,
            other_report_count: count(
                all.iter()
                    .filter(|o| o.reported == r.reported && o.id != r.id)
                    .count(),
            ),
            created_at: time(r.created_at),
            updated_at: time(r.updated_at),
            resolution_note: r.resolution_note.clone(),
            resolved_at: r.resolved_at.map(time),
        })
    }

    fn admin_place_report(&self, r: &StoredPlaceReport) -> StoreResult<AdminPlaceReport> {
        let missing = || StoreError::Internal(format!("place report {} lost its rows", r.id));
        Ok(AdminPlaceReport {
            id: r.id,
            status: r.status.as_str().to_string(),
            reason: r.reason,
            detail: r.detail.clone(),
            place: PlaceRef {
                id: r.place_id.clone(),
                name: self.posts.place_name(&r.place_id).ok_or_else(missing)?,
            },
            reporter: self.author(r.reporter).ok_or_else(missing)?,
            itinerary_id: r.itinerary_id,
            conversation_id: r.conversation_id,
            created_at: time(r.created_at),
            updated_at: time(r.updated_at),
            resolution_note: r.resolution_note.clone(),
            resolved_at: r.resolved_at.map(time),
        })
    }

    fn place_reports_where(
        &self,
        keep: impl Fn(&StoredPlaceReport) -> bool,
    ) -> StoreResult<Vec<AdminPlaceReport>> {
        let inner = self.lock();
        let mut rows: Vec<&StoredPlaceReport> =
            inner.place_reports.iter().filter(|r| keep(r)).collect();
        rows.sort_by_key(|r| (std::cmp::Reverse(r.updated_at), r.id));
        let limit = usize::try_from(LIST_MAX).unwrap_or(usize::MAX);
        rows.into_iter()
            .take(limit)
            .map(|r| self.admin_place_report(r))
            .collect()
    }

    /// One lock for the whole of 4.3.
    fn report_place_now(
        &self,
        user: Uuid,
        place_id: String,
        new: NewPlaceReport,
    ) -> StoreResult<PlaceReport> {
        let mut inner = self.lock();
        if !self.posts.place_exists(&place_id) {
            return Err(StoreError::PlaceNotFound);
        }
        if self.posts.profile_of(user).is_none() {
            return Err(StoreError::ProfileNotFound);
        }
        let at = inner.tick();
        if let Some(open) = inner.place_reports.iter_mut().find(|r| {
            r.reporter == user
                && r.place_id == place_id
                && r.reason == new.reason
                && r.status == ReportStatus::Open
        }) {
            open.detail = new.detail.or_else(|| open.detail.take());
            if new.itinerary_id.is_some() {
                open.itinerary_id = new.itinerary_id;
                open.conversation_id = new.conversation_id;
            }
            open.updated_at = at;
            return Ok(place_report(open));
        }
        let row = StoredPlaceReport {
            id: Uuid::new_v4(),
            place_id,
            reporter: user,
            reason: new.reason,
            detail: new.detail,
            itinerary_id: new.itinerary_id,
            conversation_id: new.conversation_id,
            status: ReportStatus::Open,
            resolution_note: None,
            resolved_at: None,
            created_at: at,
            updated_at: at,
        };
        let out = place_report(&row);
        inner.place_reports.push(row);
        Ok(out)
    }

    fn review_place_report_now(
        &self,
        report_id: Uuid,
        review: PlaceReportReview,
    ) -> StoreResult<AdminPlaceReport> {
        let mut inner = self.lock();
        let at = inner.tick();
        let row = inner
            .place_reports
            .iter_mut()
            .find(|r| r.id == report_id)
            .ok_or(StoreError::ReportNotFound)?;
        if row.status != ReportStatus::Open {
            return Err(StoreError::AlreadyReviewed);
        }
        row.status = review.decision.status();
        row.resolution_note = review.note;
        row.resolved_at = Some(at);
        self.admin_place_report(row)
    }

    /// One lock for the whole of 4.2.
    fn apply_now(&self, user: Uuid, new: NewApplication) -> StoreResult<Application> {
        let mut inner = self.lock();
        if let Some(place) = &new.place_id
            && !self.posts.place_exists(place)
        {
            return Err(StoreError::PlaceNotFound);
        }
        let profile = self
            .posts
            .profile_of(user)
            .ok_or(StoreError::ProfileNotFound)?;
        if profile.is_verified_business {
            return Err(StoreError::AlreadyVerifiedBusiness);
        }
        if inner
            .applications
            .iter()
            .any(|a| a.user == user && a.status == ReviewStatus::Pending)
        {
            return Err(StoreError::ApplicationPending);
        }
        let row = StoredApplication {
            id: Uuid::new_v4(),
            user,
            status: ReviewStatus::Pending,
            business_name: new.business_name,
            contact: new.contact,
            detail: new.detail,
            place_id: new.place_id,
            review_note: None,
            reviewed_by: None,
            reviewed_at: None,
            created_at: inner.tick(),
        };
        let out = application(&row);
        inner.applications.push(row);
        Ok(out)
    }

    fn posts_now(&self, admin: Uuid, query: PostQuery) -> StoreResult<Vec<AdminPost>> {
        let before = match &query.before {
            Some(b) => Some(
                DateTime::parse_from_rfc3339(b)
                    .map_err(|e| StoreError::Internal(e.to_string()))?
                    .to_utc(),
            ),
            None => None,
        };
        let limit = usize::try_from(query.limit).unwrap_or(usize::MAX);
        let posts = self
            .posts
            .promo_posts(admin, query.status, before, limit)
            .map_err(post_refusal)?;
        Ok(posts.into_iter().map(admin_post).collect())
    }

    /// One lock for the whole of 5.5, the applicant's new flag included.
    fn review_application_now(
        &self,
        admin: Uuid,
        application_id: Uuid,
        review: Review,
    ) -> StoreResult<AdminApplication> {
        let mut inner = self.lock();
        let at = inner.tick();
        let row = inner
            .applications
            .iter_mut()
            .find(|a| a.id == application_id)
            .ok_or(StoreError::ApplicationNotFound)?;
        if row.status != ReviewStatus::Pending {
            return Err(StoreError::AlreadyReviewed);
        }
        // Under the same lock as the status change: never an approved application whose
        // applicant is not a business (5.5).
        if review.decision == Decision::Approve
            && self.posts.set_verified_business(row.user, true).is_none()
        {
            return Err(StoreError::Internal(format!("no profile {}", row.user)));
        }
        row.status = review.decision.status();
        row.review_note = review.note;
        row.reviewed_by = Some(admin);
        row.reviewed_at = Some(at);
        let row = row.clone();
        self.admin_application(&row)
    }
}

impl AdminStore for InMemoryAdminStore {
    fn is_admin(&self, user: Uuid) -> StoreFuture<'_, bool> {
        ready(Ok(self.posts.profile_of(user).is_some_and(|p| p.is_admin)))
    }

    fn can_observe(&self, user: Uuid) -> StoreFuture<'_, bool> {
        ready(Ok(self
            .posts
            .profile_of(user)
            .is_some_and(|p| p.is_admin || p.is_observer)))
    }

    fn my_application(&self, user: Uuid) -> StoreFuture<'_, Option<Application>> {
        let inner = self.lock();
        ready(Ok(inner
            .applications
            .iter()
            .filter(|a| a.user == user)
            .max_by_key(|a| (a.created_at, a.id))
            .map(application)))
    }

    fn apply(&self, user: Uuid, new: NewApplication) -> StoreFuture<'_, Application> {
        ready(self.apply_now(user, new))
    }

    fn overview(&self) -> StoreFuture<'_, Overview> {
        let inner = self.lock();
        let pending_applications = count(
            inner
                .applications
                .iter()
                .filter(|a| a.status == ReviewStatus::Pending)
                .count(),
        );
        let open_reports = count(
            self.companions
                .report_records()
                .iter()
                .filter(|r| r.status == ReportStatus::Open)
                .count(),
        );
        let open_place_reports = count(
            inner
                .place_reports
                .iter()
                .filter(|r| r.status == ReportStatus::Open)
                .count(),
        );
        ready(Ok(Overview {
            pending_posts: self.posts.pending_promo_count(),
            pending_applications,
            open_reports,
            open_place_reports,
        }))
    }

    fn posts(&self, admin: Uuid, query: PostQuery) -> StoreFuture<'_, Vec<AdminPost>> {
        ready(self.posts_now(admin, query))
    }

    fn review_post(
        &self,
        admin: Uuid,
        post_id: Uuid,
        review: Review,
    ) -> StoreFuture<'_, AdminPost> {
        ready(
            self.posts
                .review_post(admin, post_id, review.decision.status(), review.note)
                .map(admin_post)
                .map_err(post_refusal),
        )
    }

    fn applications(&self, status: ReviewStatus) -> StoreFuture<'_, Vec<AdminApplication>> {
        let inner = self.lock();
        let mut rows: Vec<&StoredApplication> = inner
            .applications
            .iter()
            .filter(|a| a.status == status)
            .collect();
        if status == ReviewStatus::Pending {
            rows.sort_by_key(|a| (a.created_at, a.id));
        } else {
            rows.sort_by_key(|a| (std::cmp::Reverse(a.reviewed_at), a.id));
        }
        let limit = usize::try_from(LIST_MAX).unwrap_or(usize::MAX);
        let result = rows
            .into_iter()
            .take(limit)
            .map(|a| self.admin_application(a))
            .collect();
        ready(result)
    }

    fn review_application(
        &self,
        admin: Uuid,
        application_id: Uuid,
        review: Review,
    ) -> StoreFuture<'_, AdminApplication> {
        ready(self.review_application_now(admin, application_id, review))
    }

    fn businesses(&self) -> StoreFuture<'_, Vec<Business>> {
        let inner = self.lock();
        let mut list: Vec<Business> = self
            .posts
            .profiles()
            .into_iter()
            .filter(|p| p.is_verified_business)
            .map(|p| Business {
                id: p.id,
                approved_at: inner
                    .applications
                    .iter()
                    .filter(|a| a.user == p.id && a.status == ReviewStatus::Approved)
                    .filter_map(|a| a.reviewed_at)
                    .max()
                    .map(time),
                display_name: p.display_name,
                avatar_path: p.avatar_path,
            })
            .collect();
        list.sort_by(|a, b| {
            a.display_name
                .cmp(&b.display_name)
                .then_with(|| a.id.cmp(&b.id))
        });
        list.truncate(usize::try_from(BUSINESSES_MAX).unwrap_or(usize::MAX));
        ready(Ok(list))
    }

    fn set_business(&self, user: Uuid, verified: bool) -> StoreFuture<'_, BusinessFlag> {
        ready(
            self.posts
                .set_verified_business(user, verified)
                .map(|is_verified_business| BusinessFlag {
                    user_id: user,
                    is_verified_business,
                })
                .ok_or(StoreError::ProfileNotFound),
        )
    }

    /// The flag lives on the companions store's account, which stands for the `profiles` row.
    fn set_companion_visibility(
        &self,
        user: Uuid,
        hidden: bool,
    ) -> StoreFuture<'_, CompanionVisibility> {
        ready(
            self.companions
                .set_hidden_from_companions(user, hidden)
                .map(|hidden| CompanionVisibility {
                    user_id: user,
                    hidden,
                })
                .ok_or(StoreError::ProfileNotFound),
        )
    }

    fn reports(&self, status: ReportStatus) -> StoreFuture<'_, Vec<AdminReport>> {
        let all = self.companions.report_records();
        let mut rows: Vec<&ReportRecord> = all.iter().filter(|r| r.status == status).collect();
        rows.sort_by_key(|r| (std::cmp::Reverse(r.updated_at), r.id));
        let limit = usize::try_from(LIST_MAX).unwrap_or(usize::MAX);
        ready(Ok(rows
            .into_iter()
            .filter_map(|r| self.admin_report(r, &all))
            .take(limit)
            .collect()))
    }

    fn review_report(
        &self,
        admin: Uuid,
        report_id: Uuid,
        review: ReportReview,
    ) -> StoreFuture<'_, AdminReport> {
        let result = self
            .companions
            .review_report(
                report_id,
                admin,
                review.decision.status(),
                review.note,
                review.hide_profile,
            )
            .map_err(|r| match r {
                ReportRefusal::NotFound => StoreError::ReportNotFound,
                ReportRefusal::AlreadyReviewed => StoreError::AlreadyReviewed,
            })
            .and_then(|record| {
                let all = self.companions.report_records();
                self.admin_report(&record, &all)
                    .ok_or_else(|| StoreError::Internal("a reported account has no profile".into()))
            });
        ready(result)
    }

    fn report_place(
        &self,
        user: Uuid,
        place_id: String,
        report: NewPlaceReport,
    ) -> StoreFuture<'_, PlaceReport> {
        ready(self.report_place_now(user, place_id, report))
    }

    fn place_reports(&self, status: ReportStatus) -> StoreFuture<'_, Vec<AdminPlaceReport>> {
        ready(self.place_reports_where(|r| r.status == status))
    }

    fn conversation_place_reports(
        &self,
        conversation: Uuid,
        status: Option<ReportStatus>,
    ) -> StoreFuture<'_, Vec<AdminPlaceReport>> {
        ready(self.place_reports_where(|r| {
            r.conversation_id == Some(conversation) && status.is_none_or(|s| r.status == s)
        }))
    }

    fn review_place_report(
        &self,
        _admin: Uuid,
        report_id: Uuid,
        review: PlaceReportReview,
    ) -> StoreFuture<'_, AdminPlaceReport> {
        ready(self.review_place_report_now(report_id, review))
    }
}
