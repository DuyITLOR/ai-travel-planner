//! Posts kept in memory, for tests. Follows the same rules as the RLS policies of
//! `supabase/migrations/*_posts*.sql` (pgTAP covers the real ones).

use std::{
    collections::{BTreeSet, HashMap},
    sync::Mutex,
};

use chrono::{DateTime, Duration, SecondsFormat, TimeZone, Utc};
use uuid::Uuid;

use super::{
    model::{
        Author, Comment, Kind, MentionedPlace, NewPost, PlaceRef, Post, Profile, ProfileUpdate,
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
    created_at: DateTime<Utc>,
}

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

    fn post(&self, p: &Row, viewer: Option<Uuid>) -> StoreResult<Post> {
        let mut comments: Vec<&CommentRow> =
            self.comments.iter().filter(|c| c.post_id == p.id).collect();
        comments.sort_by_key(|c| (c.created_at, c.id));
        Ok(Post {
            id: p.id,
            kind: p.kind,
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
            like_count: self.likes.iter().filter(|(post, _)| *post == p.id).count() as i64,
            liked_by_me: viewer.is_some_and(|v| self.likes.contains(&(p.id, v))),
            comments: comments
                .into_iter()
                .map(|c| self.comment(c))
                .collect::<StoreResult<_>>()?,
        })
    }

    fn find_post(&self, id: Uuid) -> StoreResult<&Row> {
        self.posts
            .iter()
            .find(|p| p.id == id)
            .ok_or(StoreError::PostNotFound)
    }
}

impl InMemoryPostStore {
    /// What the sign-up trigger does in Postgres.
    pub fn insert_profile(&self, id: Uuid, display_name: &str, is_verified_business: bool) {
        self.inner.lock().unwrap().profiles.insert(
            id,
            Profile {
                id,
                display_name: display_name.into(),
                bio: None,
                avatar_path: None,
                is_verified_business,
            },
        );
    }

    pub fn insert_place(&self, id: &str, name: &str, category: &str, district: &str) {
        self.inner.lock().unwrap().places.insert(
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

    fn with<T>(&self, f: impl FnOnce(&mut Inner) -> StoreResult<T>) -> StoreResult<T> {
        f(&mut self.inner.lock().unwrap())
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
                    Filter::All => true,
                    Filter::Photos => !p.image_paths.is_empty(),
                    Filter::Promo => p.kind == Kind::Promo,
                    Filter::Mine => Some(p.author) == viewer,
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
            let row = Row {
                id: Uuid::new_v4(),
                author: user,
                kind: post.kind,
                body: post.body,
                place_id: post.place_id,
                image_paths: post.image_paths,
                created_at: s.tick(),
            };
            let out = s.post(&row, Some(user))?;
            s.posts.push(row);
            Ok(out)
        }))
    }

    fn delete_post(&self, user: Uuid, post_id: Uuid) -> StoreFuture<'_, Vec<String>> {
        ready(self.with(|s| {
            let post = s.find_post(post_id)?;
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
            s.find_post(post_id)?;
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
            s.find_post(post_id)?;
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
            let mut recent: Vec<&Row> = s.posts.iter().filter(|p| p.place_id.is_some()).collect();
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
