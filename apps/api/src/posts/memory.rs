//! Posts kept in memory, for tests. Follows the same rules as the RLS policies of
//! `supabase/migrations/*_posts*.sql` and `*_create_admin.sql` (pgTAP covers the real ones):
//! a post that is not `approved` exists only for its author.

use std::{
    collections::{BTreeSet, HashMap},
    sync::Mutex,
};

use chrono::{DateTime, Duration, SecondsFormat, TimeZone, Utc};
use uuid::Uuid;

use super::{
    model::{
        Author, Comment, JOURNEY_MIN, Journey, JourneyStop, Kind, MentionedPlace, NewPost,
        PlaceRef, Post, Profile, ProfileUpdate, ReviewStatus,
    },
    store::{FeedQuery, Filter, PostStore, StoreError, StoreFuture, StoreResult},
};

#[derive(Default)]
pub struct InMemoryPostStore {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    profiles: HashMap<Uuid, Profile>,
    places: HashMap<String, MentionedPlace>,
    /// Who has checked in where (`public.place_visits`).
    visits: BTreeSet<(Uuid, String)>,
    posts: Vec<Row>,
    likes: BTreeSet<(Uuid, Uuid)>,
    comments: Vec<CommentRow>,
    /// Each write is one microsecond after the previous one, so order is deterministic.
    clock: i64,
}

struct Row {
    id: Uuid,
    author: Uuid,
    kind: Kind,
    body: String,
    place_id: Option<String>,
    image_paths: Vec<String>,
    journey_place_ids: Vec<String>,
    created_at: DateTime<Utc>,
    status: ReviewStatus,
    review_note: Option<String>,
    reviewed_by: Option<Uuid>,
    reviewed_at: Option<DateTime<Utc>>,
}

impl Row {
    /// The select policy of `*_create_admin.sql`.
    fn visible_to(&self, viewer: Option<Uuid>) -> bool {
        self.status == ReviewStatus::Approved || Some(self.author) == viewer
    }
}

/// A promo post as an admin reads it (docs/contract/admin.md 5.0): the post with its
/// `reviewNote` always shown, when it was reviewed and by whom.
#[derive(Debug, Clone)]
pub struct ReviewedPost {
    pub post: Post,
    pub reviewed_at: Option<String>,
    pub reviewed_by: Option<Uuid>,
}

/// Why an admin's review of a post did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewRefusal {
    /// No promo post with this id.
    NotFound,
    /// The post is no longer `pending`.
    AlreadyReviewed,
    Internal(String),
}

/// `(lat, lon)` of every place in this store.
pub const PLACE_AT: (f64, f64) = (10.7769, 106.7009);

struct CommentRow {
    id: Uuid,
    post_id: Uuid,
    author: Uuid,
    body: String,
    created_at: DateTime<Utc>,
}

fn time(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Micros, true)
}

impl Inner {
    fn tick(&mut self) -> DateTime<Utc> {
        self.clock += 1;
        Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap() + Duration::microseconds(self.clock)
    }

    fn author(&self, id: Uuid) -> StoreResult<Author> {
        self.profiles
            .get(&id)
            .map(Profile::author)
            .ok_or_else(|| StoreError::Internal(format!("no profile {id}")))
    }

    fn comment(&self, c: &CommentRow) -> StoreResult<Comment> {
        Ok(Comment {
            id: c.id,
            post_id: c.post_id,
            body: c.body.clone(),
            created_at: time(c.created_at),
            author: self.author(c.author)?,
        })
    }

    /// Places that no longer exist drop out; fewer than two left is no journey (section 3).
    /// Every place here sits at [`PLACE_AT`].
    fn journey(&self, ids: &[String]) -> Option<Journey> {
        let stops: Vec<JourneyStop> = ids
            .iter()
            .filter_map(|id| self.places.get(id))
            .map(|p| JourneyStop {
                id: p.id.clone(),
                name: p.name.clone(),
                district: p.district.clone(),
                lat: PLACE_AT.0,
                lon: PLACE_AT.1,
            })
            .collect();
        (stops.len() >= JOURNEY_MIN).then_some(Journey { stops })
    }

    /// `viewer` reads `p`; an admin reads its `reviewNote` through [`Inner::reviewed`].
    fn post(&self, p: &Row, viewer: Option<Uuid>) -> StoreResult<Post> {
        let mut comments: Vec<&CommentRow> =
            self.comments.iter().filter(|c| c.post_id == p.id).collect();
        comments.sort_by_key(|c| (c.created_at, c.id));
        Ok(Post {
            id: p.id,
            kind: p.kind,
            status: p.status,
            review_note: p
                .review_note
                .clone()
                .filter(|_| p.status == ReviewStatus::Rejected && Some(p.author) == viewer),
            body: p.body.clone(),
            image_paths: p.image_paths.clone(),
            image_path: p.image_paths.first().cloned(),
            created_at: time(p.created_at),
            author: self.author(p.author)?,
            place: p.place_id.as_ref().and_then(|id| {
                self.places.get(id).map(|pl| PlaceRef {
                    id: pl.id.clone(),
                    name: pl.name.clone(),
                })
            }),
            journey: self.journey(&p.journey_place_ids),
            like_count: self.likes.iter().filter(|(post, _)| *post == p.id).count() as i64,
            liked_by_me: viewer.is_some_and(|v| self.likes.contains(&(p.id, v))),
            comments: comments
                .into_iter()
                .map(|c| self.comment(c))
                .collect::<StoreResult<_>>()?,
        })
    }

    /// Section 4.10: a post `user` may not see is a post that does not exist.
    fn find_post(&self, id: Uuid, user: Uuid) -> StoreResult<&Row> {
        self.posts
            .iter()
            .find(|p| p.id == id && p.visible_to(Some(user)))
            .ok_or(StoreError::PostNotFound)
    }

    fn reviewed(&self, p: &Row, admin: Uuid) -> StoreResult<ReviewedPost> {
        let mut post = self.post(p, Some(admin))?;
        post.review_note = p.review_note.clone();
        Ok(ReviewedPost {
            post,
            reviewed_at: p.reviewed_at.map(time),
            reviewed_by: p.reviewed_by,
        })
    }
}

impl InMemoryPostStore {
    /// What the sign-up trigger does in Postgres.
    pub fn insert_profile(&self, id: Uuid, display_name: &str, is_verified_business: bool) {
        self.lock().profiles.insert(
            id,
            Profile {
                id,
                display_name: display_name.into(),
                bio: None,
                avatar_path: None,
                is_verified_business,
                is_admin: false,
                is_observer: false,
            },
        );
    }

    /// What `update public.profiles set is_admin = ...` does in Postgres.
    pub fn set_admin(&self, id: Uuid, is_admin: bool) {
        if let Some(p) = self.lock().profiles.get_mut(&id) {
            p.is_admin = is_admin;
        }
    }

    /// What `update public.profiles set is_observer = ...` does in Postgres.
    pub fn set_observer(&self, id: Uuid, is_observer: bool) {
        if let Some(p) = self.lock().profiles.get_mut(&id) {
            p.is_observer = is_observer;
        }
    }

    // ---------- what the in-memory admin store reads and writes (docs/contract/admin.md) ----------

    /// The account's profile, or `None` when it has no `profiles` row.
    pub fn profile_of(&self, id: Uuid) -> Option<Profile> {
        self.lock().profiles.get(&id).cloned()
    }

    pub fn place_name(&self, id: &str) -> Option<String> {
        self.lock().places.get(id).map(|p| p.name.clone())
    }

    pub fn place_exists(&self, id: &str) -> bool {
        self.lock().places.contains_key(id)
    }

    /// Every profile, for the admin's list of businesses.
    pub fn profiles(&self) -> Vec<Profile> {
        self.lock().profiles.values().cloned().collect()
    }

    /// Sets `is_verified_business`; `None` when the account has no profile.
    pub fn set_verified_business(&self, id: Uuid, verified: bool) -> Option<bool> {
        let mut inner = self.lock();
        let p = inner.profiles.get_mut(&id)?;
        p.is_verified_business = verified;
        Some(verified)
    }

    pub fn pending_promo_count(&self) -> i64 {
        let inner = self.lock();
        let n = inner
            .posts
            .iter()
            .filter(|p| p.kind == Kind::Promo && p.status == ReviewStatus::Pending)
            .count();
        i64::try_from(n).unwrap_or(i64::MAX)
    }

    /// Promo posts with `status`, created before `before`, newest first, at most `limit`.
    pub fn promo_posts(
        &self,
        admin: Uuid,
        status: ReviewStatus,
        before: Option<DateTime<Utc>>,
        limit: usize,
    ) -> Result<Vec<ReviewedPost>, ReviewRefusal> {
        let inner = self.lock();
        let mut rows: Vec<&Row> = inner
            .posts
            .iter()
            .filter(|p| p.kind == Kind::Promo && p.status == status)
            .filter(|p| before.is_none_or(|b| p.created_at < b))
            .collect();
        rows.sort_by_key(|p| std::cmp::Reverse((p.created_at, p.id)));
        rows.into_iter()
            .take(limit)
            .map(|p| inner.reviewed(p, admin))
            .collect::<StoreResult<_>>()
            .map_err(|e| ReviewRefusal::Internal(format!("{e:?}")))
    }

    /// Approves (`note` optional) or rejects a pending promo post, in one lock.
    pub fn review_post(
        &self,
        admin: Uuid,
        post_id: Uuid,
        status: ReviewStatus,
        note: Option<String>,
    ) -> Result<ReviewedPost, ReviewRefusal> {
        let mut inner = self.lock();
        let at = inner.tick();
        let row = inner
            .posts
            .iter_mut()
            .find(|p| p.id == post_id && p.kind == Kind::Promo)
            .ok_or(ReviewRefusal::NotFound)?;
        if row.status != ReviewStatus::Pending {
            return Err(ReviewRefusal::AlreadyReviewed);
        }
        row.status = status;
        row.review_note = note;
        row.reviewed_by = Some(admin);
        row.reviewed_at = Some(at);
        let row = inner
            .posts
            .iter()
            .find(|p| p.id == post_id)
            .ok_or_else(|| ReviewRefusal::Internal("the reviewed post is gone".into()))?;
        inner
            .reviewed(row, admin)
            .map_err(|e| ReviewRefusal::Internal(format!("{e:?}")))
    }

    pub fn insert_place(&self, id: &str, name: &str, category: &str, district: &str) {
        self.lock().places.insert(
            id.into(),
            MentionedPlace {
                id: id.into(),
                name: name.into(),
                category: category.into(),
                district: district.into(),
                count: 0,
            },
        );
    }

    /// `user` has checked in at `place`.
    pub fn insert_visit(&self, user: Uuid, place: &str) {
        self.lock().visits.insert((user, place.into()));
    }

    /// What deleting a row of `public.places` does to the posts that name it.
    pub fn remove_place(&self, id: &str) {
        self.lock().places.remove(id);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn with<T>(&self, f: impl FnOnce(&mut Inner) -> StoreResult<T>) -> StoreResult<T> {
        f(&mut self.lock())
    }
}

fn ready<'a, T: Send + 'a>(r: StoreResult<T>) -> StoreFuture<'a, T> {
    Box::pin(std::future::ready(r))
}

impl PostStore for InMemoryPostStore {
    fn feed(&self, viewer: Option<Uuid>, query: FeedQuery) -> StoreFuture<'_, Vec<Post>> {
        ready(self.with(|s| {
            let before = match &query.before {
                Some(b) => Some(
                    DateTime::parse_from_rfc3339(b)
                        .map_err(|e| StoreError::Internal(e.to_string()))?
                        .to_utc(),
                ),
                None => None,
            };
            let mut rows: Vec<&Row> = s
                .posts
                .iter()
                .filter(|p| before.is_none_or(|b| p.created_at < b))
                .filter(|p| match query.filter {
                    Filter::Mine => Some(p.author) == viewer,
                    _ => p.status == ReviewStatus::Approved,
                })
                .filter(|p| match query.filter {
                    Filter::All | Filter::Mine => true,
                    Filter::Photos => !p.image_paths.is_empty(),
                    Filter::Promo => p.kind == Kind::Promo,
                })
                .collect();
            rows.sort_by_key(|p| std::cmp::Reverse((p.created_at, p.id)));
            rows.into_iter()
                .take(query.limit as usize)
                .map(|p| s.post(p, viewer))
                .collect()
        }))
    }

    fn create_post(&self, user: Uuid, post: NewPost) -> StoreFuture<'_, Post> {
        ready(self.with(|s| {
            let me = s.author(user)?;
            if post.kind == Kind::Promo && !me.is_verified_business {
                return Err(StoreError::NotVerifiedBusiness);
            }
            if let Some(place) = &post.place_id
                && !s.places.contains_key(place)
            {
                return Err(StoreError::PlaceNotFound);
            }
            if post
                .journey_place_ids
                .iter()
                .any(|id| !s.visits.contains(&(user, id.clone())))
            {
                return Err(StoreError::PlaceNotVisited);
            }
            let row = Row {
                id: Uuid::new_v4(),
                author: user,
                kind: post.kind,
                body: post.body,
                place_id: post.place_id,
                image_paths: post.image_paths,
                journey_place_ids: post.journey_place_ids,
                created_at: s.tick(),
                // The trigger `posts_set_new_status`.
                status: match post.kind {
                    Kind::Promo => ReviewStatus::Pending,
                    Kind::Moment => ReviewStatus::Approved,
                },
                review_note: None,
                reviewed_by: None,
                reviewed_at: None,
            };
            let out = s.post(&row, Some(user))?;
            s.posts.push(row);
            Ok(out)
        }))
    }

    fn delete_post(&self, user: Uuid, post_id: Uuid) -> StoreFuture<'_, Vec<String>> {
        ready(self.with(|s| {
            let post = s.find_post(post_id, user)?;
            if post.author != user {
                return Err(StoreError::NotPostAuthor);
            }
            let images = post.image_paths.clone();
            s.posts.retain(|p| p.id != post_id);
            s.likes.retain(|(p, _)| *p != post_id);
            s.comments.retain(|c| c.post_id != post_id);
            Ok(images)
        }))
    }

    fn set_like(&self, user: Uuid, post_id: Uuid, liked: bool) -> StoreFuture<'_, ()> {
        ready(self.with(|s| {
            s.find_post(post_id, user)?;
            if liked {
                s.likes.insert((post_id, user));
            } else {
                s.likes.remove(&(post_id, user));
            }
            Ok(())
        }))
    }

    fn add_comment(&self, user: Uuid, post_id: Uuid, body: String) -> StoreFuture<'_, Comment> {
        ready(self.with(|s| {
            s.find_post(post_id, user)?;
            let row = CommentRow {
                id: Uuid::new_v4(),
                post_id,
                author: user,
                body,
                created_at: s.tick(),
            };
            let out = s.comment(&row)?;
            s.comments.push(row);
            Ok(out)
        }))
    }

    fn delete_comment(&self, user: Uuid, comment_id: Uuid) -> StoreFuture<'_, ()> {
        ready(self.with(|s| {
            let c = s
                .comments
                .iter()
                .find(|c| c.id == comment_id)
                .ok_or(StoreError::CommentNotFound)?;
            if c.author != user {
                return Err(StoreError::NotCommentAuthor);
            }
            s.comments.retain(|c| c.id != comment_id);
            Ok(())
        }))
    }

    fn mentioned_places(&self, limit: u32) -> StoreFuture<'_, Vec<MentionedPlace>> {
        ready(self.with(|s| {
            let mut recent: Vec<&Row> = s
                .posts
                .iter()
                .filter(|p| p.place_id.is_some() && p.status == ReviewStatus::Approved)
                .collect();
            recent.sort_by_key(|p| std::cmp::Reverse(p.created_at));
            let mut counts: HashMap<&str, i64> = HashMap::new();
            for p in recent.into_iter().take(200) {
                *counts.entry(p.place_id.as_deref().unwrap()).or_default() += 1;
            }
            let mut out: Vec<MentionedPlace> = counts
                .into_iter()
                .filter_map(|(id, count)| {
                    s.places.get(id).map(|pl| MentionedPlace {
                        count,
                        ..pl.clone()
                    })
                })
                .collect();
            out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.id.cmp(&b.id)));
            out.truncate(limit as usize);
            Ok(out)
        }))
    }

    fn profile(&self, user: Uuid) -> StoreFuture<'_, Profile> {
        ready(self.with(|s| {
            s.profiles
                .get(&user)
                .cloned()
                .ok_or(StoreError::ProfileNotFound)
        }))
    }

    fn update_profile(&self, user: Uuid, update: ProfileUpdate) -> StoreFuture<'_, Profile> {
        ready(self.with(|s| {
            let profile = s
                .profiles
                .get_mut(&user)
                .ok_or(StoreError::ProfileNotFound)?;
            if let Some(name) = update.display_name {
                profile.display_name = name;
            }
            if let Some(bio) = update.bio {
                profile.bio = bio;
            }
            if let Some(avatar) = update.avatar_path {
                profile.avatar_path = avatar;
            }
            Ok(profile.clone())
        }))
    }
}
