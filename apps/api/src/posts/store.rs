//! Where posts live. `PgPostStore` in production, `InMemoryPostStore` in tests
//! (injected with `AppState::with_posts`, so tests reach no network).

use std::{future::Future, pin::Pin};

use uuid::Uuid;

use super::model::{Comment, MentionedPlace, NewPost, Post, Profile, ProfileUpdate};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Photos,
    Promo,
    Mine,
}

impl Filter {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "all" => Some(Self::All),
            "photos" => Some(Self::Photos),
            "promo" => Some(Self::Promo),
            "mine" => Some(Self::Mine),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Photos => "photos",
            Self::Promo => "promo",
            Self::Mine => "mine",
        }
    }
}

#[derive(Debug, Clone)]
pub struct FeedQuery {
    pub filter: Filter,
    /// Only posts created strictly before this instant (RFC 3339, UTC, microseconds).
    pub before: Option<String>,
    /// How many posts to return at most; the handler asks for one more than a page.
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    PostNotFound,
    CommentNotFound,
    ProfileNotFound,
    /// `placeId` names no place.
    PlaceNotFound,
    /// `journeyPlaceIds` names a place the author has not checked in at.
    PlaceNotVisited,
    NotPostAuthor,
    NotCommentAuthor,
    NotVerifiedBusiness,
    /// No database configured, or it cannot be reached.
    Unavailable,
    Internal(String),
}

pub type StoreResult<T> = Result<T, StoreError>;
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = StoreResult<T>> + Send + 'a>>;

/// Every call acts as `user` (or as a guest when `viewer` is `None`): a store must not let
/// a user act for someone else.
pub trait PostStore: Send + Sync {
    /// Newest first; `likedByMe` is computed for `viewer`.
    fn feed(&self, viewer: Option<Uuid>, query: FeedQuery) -> StoreFuture<'_, Vec<Post>>;
    fn create_post(&self, user: Uuid, post: NewPost) -> StoreFuture<'_, Post>;
    /// Returns the deleted post's `imagePaths`.
    fn delete_post(&self, user: Uuid, post_id: Uuid) -> StoreFuture<'_, Vec<String>>;
    /// Idempotent both ways.
    fn set_like(&self, user: Uuid, post_id: Uuid, liked: bool) -> StoreFuture<'_, ()>;
    fn add_comment(&self, user: Uuid, post_id: Uuid, body: String) -> StoreFuture<'_, Comment>;
    fn delete_comment(&self, user: Uuid, comment_id: Uuid) -> StoreFuture<'_, ()>;
    fn mentioned_places(&self, limit: u32) -> StoreFuture<'_, Vec<MentionedPlace>>;
    fn profile(&self, user: Uuid) -> StoreFuture<'_, Profile>;
    /// Changes only the fields that are `Some`; an empty update changes nothing.
    fn update_profile(&self, user: Uuid, update: ProfileUpdate) -> StoreFuture<'_, Profile>;
}
