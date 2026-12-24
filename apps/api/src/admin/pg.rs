//! Admin review and business applications in Supabase Postgres.
//!
//! `/me/business-application` acts as the caller (`db::begin_as`), so the RLS policies and column
//! grants of `supabase/migrations/*_create_admin.sql` still decide what a user may file. The admin
//! calls run as the api's own role: the handler has checked `profiles.is_admin` (or, for every
//! `GET /admin/*`, `is_admin or is_observer`) first, and no user grant covers the review columns
//! (docs/contract/admin.md, introduction). Each call is one transaction. `POST /places/{placeId}/reports` also runs as the api's role: users have no grant on
//! `place_reports`, and the reporter is always the signed-in caller.

use serde::de::DeserializeOwned;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{
    model::{
        AdminApplication, AdminPlaceReport, AdminPost, AdminReport, Application, BUSINESSES_MAX,
        Business, BusinessFlag, CompanionVisibility, Decision, LIST_MAX, NewApplication,
        NewPlaceReport, Overview, PlaceReport, PlaceReportReview, ReportDecision, ReportReview,
        Review,
    },
    store::{AdminStore, PostQuery, StoreError, StoreFuture, StoreResult},
};
use crate::{
    companions::model::ReportStatus,
    db::{Db, begin_as},
    posts::{
        model::ReviewStatus,
        pg::{comment_json, post_json, time},
    },
};

pub struct PgAdminStore {
    db: Db,
}

impl PgAdminStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    fn pool(&self) -> StoreResult<&PgPool> {
        self.db.pool().ok_or(StoreError::Unavailable)
    }

    /// A transaction as the api's own role, for an admin the handler has checked.
    async fn begin(&self) -> StoreResult<Transaction<'static, Postgres>> {
        self.pool()?.begin().await.map_err(db_error)
    }

    /// A transaction acting as `user`.
    async fn begin_as(&self, user: Uuid) -> StoreResult<Transaction<'static, Postgres>> {
        begin_as(self.pool()?, Some(user)).await.map_err(db_error)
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

fn parse<T: DeserializeOwned>(text: &str) -> StoreResult<T> {
    serde_json::from_str(text).map_err(|e| StoreError::Internal(format!("decoding a row: {e}")))
}

// The SQL is assembled from literals at compile time (`concat!`), so every query is a
// `&'static str` and no value ever reaches it except through `.bind()`.

/// An application `a` as contract JSON (section 4.0).
macro_rules! application_json {
    () => {
        concat!(
            "json_build_object(
               'id', a.id, 'status', a.status, 'businessName', a.business_name,
               'contact', a.contact, 'detail', a.detail, 'placeId', a.place_id,
               'reviewNote', a.review_note,
               'reviewedAt', ",
            time!("a.reviewed_at"),
            ",
               'createdAt', ",
            time!("a.created_at"),
            ")"
        )
    };
}

/// Author JSON of the profile `$alias`.
macro_rules! author_json {
    ($alias:literal) => {
        concat!(
            "json_build_object('id', ",
            $alias,
            ".id, 'displayName', ",
            $alias,
            ".display_name, 'avatarPath', ",
            $alias,
            ".avatar_path, 'isVerifiedBusiness', ",
            $alias,
            ".is_verified_business)"
        )
    };
}

/// An application `a` with its applicant `u` (section 5.0 AdminApplication).
macro_rules! admin_application_json {
    () => {
        concat!(
            "(",
            application_json!(),
            ")::jsonb || jsonb_build_object('applicant', ",
            author_json!("u"),
            ")"
        )
    };
}

/// A post `p` as an admin reads it (section 5.0 AdminPost): `reviewNote` always shown.
/// `$1` is the admin's id as text.
macro_rules! admin_post_json {
    () => {
        concat!(
            "(",
            post_json!(),
            ")::jsonb || jsonb_build_object('reviewNote', p.review_note,
               'reviewedAt', ",
            time!("p.reviewed_at"),
            ", 'reviewedBy', p.reviewed_by)"
        )
    };
}

/// A report `r` with its reporter `rp` and reported user `rd` (section 5.0 AdminReport).
macro_rules! report_json {
    () => {
        concat!(
            "json_build_object(
               'id', r.id, 'status', r.status, 'reason', r.reason, 'detail', r.detail,
               'reporter', ",
            author_json!("rp"),
            ", 'reported', ",
            author_json!("rd"),
            ",
               'reportedHidden', rd.hidden_from_companions,
               'otherReportCount', (select count(*) from public.user_reports o
                                    where o.reported_id = r.reported_id and o.id <> r.id),
               'createdAt', ",
            time!("r.created_at"),
            ", 'updatedAt', ",
            time!("r.updated_at"),
            ", 'resolutionNote', r.resolution_note, 'resolvedAt', ",
            time!("r.resolved_at"),
            ")"
        )
    };
}

/// `$1` user. The newest of the caller's applications.
const MY_APPLICATION_SQL: &str = concat!(
    "select (",
    application_json!(),
    ")::text from public.business_applications a
     where a.user_id = $1::uuid
     order by a.created_at desc, a.id desc limit 1"
);

/// `$1` user, `$2` business name, `$3` contact, `$4` detail, `$5` place id.
const APPLY_SQL: &str = concat!(
    "with a as (
       insert into public.business_applications (user_id, business_name, contact, detail, place_id)
       values ($1::uuid, $2, $3, $4, $5)
       returning *)
     select (",
    application_json!(),
    ")::text from a"
);

const OVERVIEW_SQL: &str = "select
       (select count(*) from public.posts where kind = 'promo' and status = 'pending'),
       (select count(*) from public.business_applications where status = 'pending'),
       (select count(*) from public.user_reports where status = 'open'),
       (select count(*) from public.place_reports where status = 'open')";

/// `$1` admin, `$2` status, `$3` before, `$4` limit.
const ADMIN_POSTS_SQL: &str = concat!(
    "with page as (
       select * from public.posts p
       where p.kind = 'promo' and p.status = $2
         and ($3::timestamptz is null or p.created_at < $3::timestamptz)
       order by p.created_at desc, p.id desc
       limit $4)
     select coalesce(json_agg(",
    admin_post_json!(),
    " order by p.created_at desc, p.id desc), '[]'::json)::text
     from page p
     join public.profiles a on a.id = p.author_id
     left join public.places pl on pl.id = p.place_id"
);

/// `$1` admin, `$2` post id.
const ONE_ADMIN_POST_SQL: &str = concat!(
    "select (",
    admin_post_json!(),
    ")::text
     from public.posts p
     join public.profiles a on a.id = p.author_id
     left join public.places pl on pl.id = p.place_id
     where p.id = $2::uuid"
);

/// `$1` status, `$2` limit. Pending: oldest first; the others: last reviewed first (5.4).
const APPLICATIONS_SQL: &str = concat!(
    "with page as (
       select a.*, row_number() over (
                 order by case when $1 = 'pending' then a.created_at end asc nulls last,
                          a.reviewed_at desc nulls last, a.created_at, a.id) as rn
       from public.business_applications a
       where a.status = $1
       order by rn
       limit $2)
     select coalesce(json_agg(",
    admin_application_json!(),
    " order by a.rn), '[]'::json)::text
     from page a join public.profiles u on u.id = a.user_id"
);

/// `$1` application id.
const ONE_APPLICATION_SQL: &str = concat!(
    "select (",
    admin_application_json!(),
    ")::text
     from public.business_applications a join public.profiles u on u.id = a.user_id
     where a.id = $1::uuid"
);

/// `$1` limit. Verified businesses by name then id, each with the `reviewedAt` of its latest
/// approved application (5.6).
const BUSINESSES_SQL: &str = concat!(
    "with page as (
       select p.id, p.display_name, p.avatar_path from public.profiles p
       where p.is_verified_business
       order by p.display_name, p.id
       limit $1)
     select coalesce(json_agg(json_build_object(
              'id', p.id, 'displayName', p.display_name, 'avatarPath', p.avatar_path,
              'approvedAt', ",
    time!("x.approved_at"),
    ") order by p.display_name, p.id), '[]'::json)::text
     from page p
     left join lateral (
       select max(a.reviewed_at) as approved_at from public.business_applications a
       where a.user_id = p.id and a.status = 'approved') x on true"
);

/// `$1` status, `$2` limit.
const REPORTS_SQL: &str = concat!(
    "with page as (
       select * from public.user_reports r
       where r.status = $1
       order by r.updated_at desc, r.id
       limit $2)
     select coalesce(json_agg(",
    report_json!(),
    " order by r.updated_at desc, r.id), '[]'::json)::text
     from page r
     join public.profiles rp on rp.id = r.reporter_id
     join public.profiles rd on rd.id = r.reported_id"
);

/// `$1` report id.
const ONE_REPORT_SQL: &str = concat!(
    "select (",
    report_json!(),
    ")::text
     from public.user_reports r
     join public.profiles rp on rp.id = r.reporter_id
     join public.profiles rd on rd.id = r.reported_id
     where r.id = $1::uuid"
);

/// `$1` place id, `$2` reporter, `$3` reason, `$4` detail, `$5` itinerary, `$6` its
/// conversation. The conflict target is `place_reports_one_open_idx`: the caller's open report is
/// updated, keeping its note when the new one has none, and its link when the new one has no
/// itinerary (4.3 "Báo từ một lịch"). An itinerary or conversation deleted since the handler
/// read it is stored as `null`, as `on delete set null` would have left it.
const REPORT_PLACE_SQL: &str = concat!(
    "with r as (
       insert into public.place_reports as pr
         (place_id, reporter_id, reason, detail, itinerary_id, conversation_id)
       values ($1, $2::uuid, $3, $4,
               (select i.id from public.itineraries i where i.id = $5::uuid),
               (select c.id from public.agent_conversations c where c.id = $6::uuid))
       on conflict (reporter_id, place_id, reason) where status = 'open'
       do update set detail = coalesce(excluded.detail, pr.detail),
                     itinerary_id = coalesce(excluded.itinerary_id, pr.itinerary_id),
                     conversation_id = case when $5::uuid is null then pr.conversation_id
                                            else excluded.conversation_id end,
                     updated_at = now()
       returning *)
     select json_build_object(
              'id', r.id, 'placeId', r.place_id, 'reason', r.reason, 'detail', r.detail,
              'status', r.status, 'createdAt', ",
    time!("r.created_at"),
    ", 'updatedAt', ",
    time!("r.updated_at"),
    ")::text from r"
);

/// A place report `r` with its place `pl` and reporter `rp` (section 5.0 AdminPlaceReport).
macro_rules! place_report_json {
    () => {
        concat!(
            "json_build_object(
               'id', r.id, 'status', r.status, 'reason', r.reason, 'detail', r.detail,
               'place', json_build_object('id', pl.id, 'name', pl.name),
               'reporter', ",
            author_json!("rp"),
            ", 'itineraryId', r.itinerary_id, 'conversationId', r.conversation_id, 'createdAt', ",
            time!("r.created_at"),
            ", 'updatedAt', ",
            time!("r.updated_at"),
            ", 'resolutionNote', r.resolution_note, 'resolvedAt', ",
            time!("r.resolved_at"),
            ")"
        )
    };
}

/// `$1` status, `$2` limit.
const PLACE_REPORTS_SQL: &str = concat!(
    "with page as (
       select * from public.place_reports r
       where r.status = $1
       order by r.updated_at desc, r.id
       limit $2)
     select coalesce(json_agg(",
    place_report_json!(),
    " order by r.updated_at desc, r.id), '[]'::json)::text
     from page r
     join public.places pl on pl.id = r.place_id
     join public.profiles rp on rp.id = r.reporter_id"
);

/// `$1` conversation, `$2` status or `null` for every status, `$3` limit (5.11).
const CONVERSATION_PLACE_REPORTS_SQL: &str = concat!(
    "with page as (
       select * from public.place_reports r
       where r.conversation_id = $1::uuid and ($2::text is null or r.status = $2)
       order by r.updated_at desc, r.id
       limit $3)
     select coalesce(json_agg(",
    place_report_json!(),
    " order by r.updated_at desc, r.id), '[]'::json)::text
     from page r
     join public.places pl on pl.id = r.place_id
     join public.profiles rp on rp.id = r.reporter_id"
);

/// `$1` report id.
const ONE_PLACE_REPORT_SQL: &str = concat!(
    "select (",
    place_report_json!(),
    ")::text
     from public.place_reports r
     join public.places pl on pl.id = r.place_id
     join public.profiles rp on rp.id = r.reporter_id
     where r.id = $1::uuid"
);

/// Section 2 step 8: only a waiting row is reviewed. `status` is read under a row lock so two
/// admins cannot both review it.
fn waiting(status: Option<String>, waiting: &str, missing: StoreError) -> StoreResult<()> {
    match status.as_deref() {
        None => Err(missing),
        Some(s) if s == waiting => Ok(()),
        Some(_) => Err(StoreError::AlreadyReviewed),
    }
}

impl AdminStore for PgAdminStore {
    fn is_admin(&self, user: Uuid) -> StoreFuture<'_, bool> {
        Box::pin(async move {
            let flag: Option<bool> =
                sqlx::query_scalar("select is_admin from public.profiles where id = $1::uuid")
                    .bind(user.to_string())
                    .fetch_optional(self.pool()?)
                    .await
                    .map_err(db_error)?;
            Ok(flag == Some(true))
        })
    }

    fn can_observe(&self, user: Uuid) -> StoreFuture<'_, bool> {
        Box::pin(async move {
            let flag: Option<bool> = sqlx::query_scalar(
                "select is_admin or is_observer from public.profiles where id = $1::uuid",
            )
            .bind(user.to_string())
            .fetch_optional(self.pool()?)
            .await
            .map_err(db_error)?;
            Ok(flag == Some(true))
        })
    }

    fn my_application(&self, user: Uuid) -> StoreFuture<'_, Option<Application>> {
        Box::pin(async move {
            let mut tx = self.begin_as(user).await?;
            let text: Option<String> = sqlx::query_scalar(MY_APPLICATION_SQL)
                .bind(user.to_string())
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            text.as_deref().map(parse).transpose()
        })
    }

    fn apply(&self, user: Uuid, new: NewApplication) -> StoreFuture<'_, Application> {
        Box::pin(async move {
            let mut tx = self.begin_as(user).await?;
            // Section 2 step 6: an unknown place is a field error, before the 404 and 409s.
            if let Some(place) = &new.place_id {
                let known: bool =
                    sqlx::query_scalar("select exists (select 1 from public.places where id = $1)")
                        .bind(place)
                        .fetch_one(&mut *tx)
                        .await
                        .map_err(db_error)?;
                if !known {
                    return Err(StoreError::PlaceNotFound);
                }
            }
            let verified: Option<bool> = sqlx::query_scalar(
                "select is_verified_business from public.profiles where id = $1::uuid",
            )
            .bind(user.to_string())
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
            match verified {
                None => return Err(StoreError::ProfileNotFound),
                Some(true) => return Err(StoreError::AlreadyVerifiedBusiness),
                Some(false) => {}
            }
            let pending: bool = sqlx::query_scalar(
                "select exists (select 1 from public.business_applications
                                where user_id = $1::uuid and status = 'pending')",
            )
            .bind(user.to_string())
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
            if pending {
                return Err(StoreError::ApplicationPending);
            }
            let text: String = sqlx::query_scalar(APPLY_SQL)
                .bind(user.to_string())
                .bind(&new.business_name)
                .bind(&new.contact)
                .bind(&new.detail)
                .bind(&new.place_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| {
                    let db = e.as_database_error();
                    let code = db.and_then(|d| d.code()).map(|c| c.into_owned());
                    let constraint = db.and_then(|d| d.constraint()).unwrap_or_default();
                    match code.as_deref() {
                        // business_applications_one_pending_idx: a second request got there first.
                        Some("23505") => StoreError::ApplicationPending,
                        Some("23503") if constraint.contains("place_id") => {
                            StoreError::PlaceNotFound
                        }
                        Some("23503") => StoreError::ProfileNotFound,
                        // RLS refused: the caller became a business after the check.
                        Some("42501") => StoreError::AlreadyVerifiedBusiness,
                        _ => db_error(e),
                    }
                })?;
            tx.commit().await.map_err(db_error)?;
            parse(&text)
        })
    }

    fn overview(&self) -> StoreFuture<'_, Overview> {
        Box::pin(async move {
            let (pending_posts, pending_applications, open_reports, open_place_reports): (
                i64,
                i64,
                i64,
                i64,
            ) = sqlx::query_as(OVERVIEW_SQL)
                .fetch_one(self.pool()?)
                .await
                .map_err(db_error)?;
            Ok(Overview {
                pending_posts,
                pending_applications,
                open_reports,
                open_place_reports,
            })
        })
    }

    fn posts(&self, admin: Uuid, query: PostQuery) -> StoreFuture<'_, Vec<AdminPost>> {
        Box::pin(async move {
            let text: String = sqlx::query_scalar(ADMIN_POSTS_SQL)
                .bind(admin.to_string())
                .bind(query.status.as_str())
                .bind(query.before)
                .bind(i64::from(query.limit))
                .fetch_one(self.pool()?)
                .await
                .map_err(db_error)?;
            parse(&text)
        })
    }

    fn review_post(
        &self,
        admin: Uuid,
        post_id: Uuid,
        review: Review,
    ) -> StoreFuture<'_, AdminPost> {
        Box::pin(async move {
            let mut tx = self.begin().await?;
            let status: Option<String> = sqlx::query_scalar(
                "select status from public.posts
                 where id = $1::uuid and kind = 'promo' for update",
            )
            .bind(post_id.to_string())
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
            waiting(status, "pending", StoreError::PostNotFound)?;
            sqlx::query(
                "update public.posts
                 set status = $2, review_note = $3, reviewed_by = $4::uuid, reviewed_at = now()
                 where id = $1::uuid",
            )
            .bind(post_id.to_string())
            .bind(review.decision.status().as_str())
            .bind(&review.note)
            .bind(admin.to_string())
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
            let text: String = sqlx::query_scalar(ONE_ADMIN_POST_SQL)
                .bind(admin.to_string())
                .bind(post_id.to_string())
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            parse(&text)
        })
    }

    fn applications(&self, status: ReviewStatus) -> StoreFuture<'_, Vec<AdminApplication>> {
        Box::pin(async move {
            let text: String = sqlx::query_scalar(APPLICATIONS_SQL)
                .bind(status.as_str())
                .bind(i64::from(LIST_MAX))
                .fetch_one(self.pool()?)
                .await
                .map_err(db_error)?;
            parse(&text)
        })
    }

    fn review_application(
        &self,
        admin: Uuid,
        application_id: Uuid,
        review: Review,
    ) -> StoreFuture<'_, AdminApplication> {
        Box::pin(async move {
            let mut tx = self.begin().await?;
            let row: Option<(String, String)> = sqlx::query_as(
                "select user_id::text, status from public.business_applications
                 where id = $1::uuid for update",
            )
            .bind(application_id.to_string())
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
            let (applicant, status) = row.unzip();
            waiting(status, "pending", StoreError::ApplicationNotFound)?;
            sqlx::query(
                "update public.business_applications
                 set status = $2, review_note = $3, reviewed_by = $4::uuid, reviewed_at = now()
                 where id = $1::uuid",
            )
            .bind(application_id.to_string())
            .bind(review.decision.status().as_str())
            .bind(&review.note)
            .bind(admin.to_string())
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
            // Section 5.5: in the same transaction as the status change.
            if review.decision == Decision::Approve {
                sqlx::query(
                    "update public.profiles set is_verified_business = true where id = $1::uuid",
                )
                .bind(applicant)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            }
            let text: String = sqlx::query_scalar(ONE_APPLICATION_SQL)
                .bind(application_id.to_string())
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            parse(&text)
        })
    }

    fn businesses(&self) -> StoreFuture<'_, Vec<Business>> {
        Box::pin(async move {
            let text: String = sqlx::query_scalar(BUSINESSES_SQL)
                .bind(i64::from(BUSINESSES_MAX))
                .fetch_one(self.pool()?)
                .await
                .map_err(db_error)?;
            parse(&text)
        })
    }

    fn set_business(&self, user: Uuid, verified: bool) -> StoreFuture<'_, BusinessFlag> {
        Box::pin(async move {
            let stored: Option<bool> = sqlx::query_scalar(
                "update public.profiles set is_verified_business = $2
                 where id = $1::uuid returning is_verified_business",
            )
            .bind(user.to_string())
            .bind(verified)
            .fetch_optional(self.pool()?)
            .await
            .map_err(db_error)?;
            let is_verified_business = stored.ok_or(StoreError::ProfileNotFound)?;
            Ok(BusinessFlag {
                user_id: user,
                is_verified_business,
            })
        })
    }

    /// As the api's role, like 5.7: no user grant covers `hidden_from_companions`.
    fn set_companion_visibility(
        &self,
        user: Uuid,
        hidden: bool,
    ) -> StoreFuture<'_, CompanionVisibility> {
        Box::pin(async move {
            let stored: Option<bool> = sqlx::query_scalar(
                "update public.profiles set hidden_from_companions = $2
                 where id = $1::uuid returning hidden_from_companions",
            )
            .bind(user.to_string())
            .bind(hidden)
            .fetch_optional(self.pool()?)
            .await
            .map_err(db_error)?;
            let hidden = stored.ok_or(StoreError::ProfileNotFound)?;
            Ok(CompanionVisibility {
                user_id: user,
                hidden,
            })
        })
    }

    fn reports(&self, status: ReportStatus) -> StoreFuture<'_, Vec<AdminReport>> {
        Box::pin(async move {
            let text: String = sqlx::query_scalar(REPORTS_SQL)
                .bind(status.as_str())
                .bind(i64::from(LIST_MAX))
                .fetch_one(self.pool()?)
                .await
                .map_err(db_error)?;
            parse(&text)
        })
    }

    fn review_report(
        &self,
        admin: Uuid,
        report_id: Uuid,
        review: ReportReview,
    ) -> StoreFuture<'_, AdminReport> {
        Box::pin(async move {
            let mut tx = self.begin().await?;
            let row: Option<(String, String)> = sqlx::query_as(
                "select reported_id::text, status from public.user_reports
                 where id = $1::uuid for update",
            )
            .bind(report_id.to_string())
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
            let (reported, status) = row.unzip();
            waiting(status, "open", StoreError::ReportNotFound)?;
            // Only `reason` and `detail` fire the triggers that move `updated_at` and reopen.
            sqlx::query(
                "update public.user_reports
                 set status = $2, resolution_note = $3, resolved_by = $4::uuid,
                     resolved_at = now()
                 where id = $1::uuid",
            )
            .bind(report_id.to_string())
            .bind(review.decision.status().as_str())
            .bind(&review.note)
            .bind(admin.to_string())
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
            if review.hide_profile && review.decision == ReportDecision::Resolve {
                sqlx::query(
                    "update public.profiles set hidden_from_companions = true
                     where id = $1::uuid",
                )
                .bind(reported)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            }
            let text: String = sqlx::query_scalar(ONE_REPORT_SQL)
                .bind(report_id.to_string())
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            parse(&text)
        })
    }

    fn report_place(
        &self,
        user: Uuid,
        place_id: String,
        new: NewPlaceReport,
    ) -> StoreFuture<'_, PlaceReport> {
        Box::pin(async move {
            let text: String = sqlx::query_scalar(REPORT_PLACE_SQL)
                .bind(&place_id)
                .bind(user.to_string())
                .bind(new.reason.as_str())
                .bind(&new.detail)
                .bind(new.itinerary_id.map(|id| id.to_string()))
                .bind(new.conversation_id.map(|id| id.to_string()))
                .fetch_one(self.pool()?)
                .await
                .map_err(|e| {
                    let db = e.as_database_error();
                    let code = db.and_then(|d| d.code()).map(|c| c.into_owned());
                    let constraint = db.and_then(|d| d.constraint()).unwrap_or_default();
                    match code.as_deref() {
                        Some("23503") if constraint.contains("place_id") => {
                            StoreError::PlaceNotFound
                        }
                        Some("23503") => StoreError::ProfileNotFound,
                        _ => db_error(e),
                    }
                })?;
            parse(&text)
        })
    }

    fn place_reports(&self, status: ReportStatus) -> StoreFuture<'_, Vec<AdminPlaceReport>> {
        Box::pin(async move {
            let text: String = sqlx::query_scalar(PLACE_REPORTS_SQL)
                .bind(status.as_str())
                .bind(i64::from(LIST_MAX))
                .fetch_one(self.pool()?)
                .await
                .map_err(db_error)?;
            parse(&text)
        })
    }

    fn conversation_place_reports(
        &self,
        conversation: Uuid,
        status: Option<ReportStatus>,
    ) -> StoreFuture<'_, Vec<AdminPlaceReport>> {
        Box::pin(async move {
            let text: String = sqlx::query_scalar(CONVERSATION_PLACE_REPORTS_SQL)
                .bind(conversation.to_string())
                .bind(status.map(ReportStatus::as_str))
                .bind(i64::from(LIST_MAX))
                .fetch_one(self.pool()?)
                .await
                .map_err(db_error)?;
            parse(&text)
        })
    }

    fn review_place_report(
        &self,
        admin: Uuid,
        report_id: Uuid,
        review: PlaceReportReview,
    ) -> StoreFuture<'_, AdminPlaceReport> {
        Box::pin(async move {
            let mut tx = self.begin().await?;
            let status: Option<String> = sqlx::query_scalar(
                "select status from public.place_reports where id = $1::uuid for update",
            )
            .bind(report_id.to_string())
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
            waiting(status, "open", StoreError::ReportNotFound)?;
            sqlx::query(
                "update public.place_reports
                 set status = $2, resolution_note = $3, resolved_by = $4::uuid,
                     resolved_at = now()
                 where id = $1::uuid",
            )
            .bind(report_id.to_string())
            .bind(review.decision.status().as_str())
            .bind(&review.note)
            .bind(admin.to_string())
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
            let text: String = sqlx::query_scalar(ONE_PLACE_REPORT_SQL)
                .bind(report_id.to_string())
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            parse(&text)
        })
    }
}
