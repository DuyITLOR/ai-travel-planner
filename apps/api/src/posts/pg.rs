//! Posts in Supabase Postgres.
//!
//! Every call runs in a transaction that first switches to the caller's Postgres role
//! (`authenticated` with the caller's id as `sub`, or `anon` for a guest), the way PostgREST
//! does. RLS and the column grants of `supabase/migrations/*_posts*.sql` therefore still
//! decide what a user may do; the checks here only turn their refusals into clear errors.

use serde::de::DeserializeOwned;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    model::{Comment, Kind, MentionedPlace, NewPost, Post, Profile},
    store::{FeedQuery, PostStore, StoreError, StoreFuture, StoreResult},
};
use crate::db::Db;

pub struct PgPostStore {
    db: Db,
}

impl PgPostStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// A transaction acting as `user` (or as a guest).
    async fn begin(&self, user: Option<Uuid>) -> StoreResult<Transaction<'static, Postgres>> {
        let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
        let mut tx = pool.begin().await.map_err(db_error)?;
        let (role, claims) = match user {
            Some(u) => (
                "authenticated",
                json!({ "sub": u.to_string(), "role": "authenticated" }),
            ),
            None => ("anon", json!({ "role": "anon" })),
        };
        sqlx::query(
            "select set_config('role', $1, true), set_config('request.jwt.claims', $2, true)",
        )
        .bind(role)
        .bind(claims.to_string())
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        Ok(tx)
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

fn sql_state(err: &sqlx::Error) -> Option<String> {
    err.as_database_error()
        .and_then(|e| e.code())
        .map(|c| c.into_owned())
}

fn parse<T: DeserializeOwned>(text: &str) -> StoreResult<T> {
    serde_json::from_str(text).map_err(|e| StoreError::Internal(format!("decoding a row: {e}")))
}

// The SQL is assembled from literals at compile time (`concat!`), so every query is a
// `&'static str` and no value ever reaches it except through `.bind()`.

macro_rules! time {
    ($col:literal) => {
        concat!(
            "to_char(",
            $col,
            r#" at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')"#
        )
    };
}

/// A comment `c` (joined with its author `ca`) as contract JSON.
macro_rules! comment_json {
    () => {
        concat!(
            "json_build_object(
               'id', c.id, 'postId', c.post_id, 'body', c.body,
               'createdAt', ",
            time!("c.created_at"),
            ",
               'author', json_build_object('id', ca.id, 'displayName', ca.display_name,
                                           'isVerifiedBusiness', ca.is_verified_business))"
        )
    };
}

/// A post `p` (joined with its author `a` and place `pl`) as contract JSON.
/// `$1` is the viewer's id as text, or null for a guest.
macro_rules! post_json {
    () => {
        concat!(
            "json_build_object(
               'id', p.id, 'kind', p.kind, 'body', p.body, 'imagePath', p.image_path,
               'createdAt', ",
            time!("p.created_at"),
            ",
               'author', json_build_object('id', a.id, 'displayName', a.display_name,
                                           'isVerifiedBusiness', a.is_verified_business),
               'place', case when pl.id is null then null
                             else json_build_object('id', pl.id, 'name', pl.name) end,
               'likeCount', (select count(*) from public.post_likes l where l.post_id = p.id),
               'likedByMe', coalesce($1::uuid is not null and exists (
                  select 1 from public.post_likes l
                  where l.post_id = p.id and l.user_id = $1::uuid), false),
               'comments', coalesce((
                  select json_agg(",
            comment_json!(),
            " order by c.created_at, c.id)
                  from public.post_comments c join public.profiles ca on ca.id = c.author_id
                  where c.post_id = p.id), '[]'::json))"
        )
    };
}

/// `$1` viewer, `$2` filter, `$3` before, `$4` limit.
const FEED_SQL: &str = concat!(
    "with page as (
       select * from public.posts p
       where ($3::timestamptz is null or p.created_at < $3::timestamptz)
         and case $2
               when 'photos' then p.image_path is not null
               when 'promo' then p.kind = 'promo'
               when 'mine' then p.author_id = $1::uuid
               else true
             end
       order by p.created_at desc, p.id desc
       limit $4)
     select coalesce(json_agg(",
    post_json!(),
    " order by p.created_at desc, p.id desc), '[]'::json)::text
     from page p
     join public.profiles a on a.id = p.author_id
     left join public.places pl on pl.id = p.place_id"
);

/// `$1` viewer, `$2` post id.
const ONE_POST_SQL: &str = concat!(
    "select (",
    post_json!(),
    ")::text
     from public.posts p
     join public.profiles a on a.id = p.author_id
     left join public.places pl on pl.id = p.place_id
     where p.id = $2::uuid"
);

/// `$1` comment id.
const ONE_COMMENT_SQL: &str = concat!(
    "select (",
    comment_json!(),
    ")::text
     from public.post_comments c join public.profiles ca on ca.id = c.author_id
     where c.id = $1::uuid"
);

const MENTIONED_SQL: &str = "
  with recent as (
    select place_id from public.posts
    where place_id is not null
    order by created_at desc
    limit 200),
  top as (
    select place_id, count(*) as n from recent
    group by place_id
    order by n desc, place_id
    limit $1)
  select coalesce(json_agg(json_build_object(
           'id', pl.id, 'name', pl.name, 'category', pl.category,
           'district', pl.district, 'count', t.n)
         order by t.n desc, pl.id), '[]'::json)::text
  from top t join public.places pl on pl.id = t.place_id";

const PROFILE_SQL: &str = "
  select json_build_object('id', id, 'displayName', display_name,
                           'isVerifiedBusiness', is_verified_business)::text
  from public.profiles where id = $1::uuid";

/// The author of a row, or `None` when it does not exist.
async fn author_of(
    tx: &mut Transaction<'static, Postgres>,
    sql: &'static str,
    id: Uuid,
) -> StoreResult<Option<String>> {
    sqlx::query_scalar::<_, String>(sql)
        .bind(id.to_string())
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)
}

async fn post_exists(tx: &mut Transaction<'static, Postgres>, id: Uuid) -> StoreResult<()> {
    author_of(
        tx,
        "select author_id::text from public.posts where id = $1::uuid",
        id,
    )
    .await?
    .map(|_| ())
    .ok_or(StoreError::PostNotFound)
}

impl PostStore for PgPostStore {
    fn feed(&self, viewer: Option<Uuid>, query: FeedQuery) -> StoreFuture<'_, Vec<Post>> {
        Box::pin(async move {
            let mut tx = self.begin(viewer).await?;
            let text: String = sqlx::query_scalar(FEED_SQL)
                .bind(viewer.map(|u| u.to_string()))
                .bind(query.filter.as_str())
                .bind(query.before)
                .bind(i64::from(query.limit))
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            parse(&text)
        })
    }

    fn create_post(&self, user: Uuid, post: NewPost) -> StoreFuture<'_, Post> {
        Box::pin(async move {
            let mut tx = self.begin(Some(user)).await?;
            if post.kind == Kind::Promo {
                let verified: Option<bool> = sqlx::query_scalar(
                    "select is_verified_business from public.profiles where id = $1::uuid",
                )
                .bind(user.to_string())
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
                if verified != Some(true) {
                    return Err(StoreError::NotVerifiedBusiness);
                }
            }
            let kind = match post.kind {
                Kind::Moment => "moment",
                Kind::Promo => "promo",
            };
            let id: String = sqlx::query_scalar(
                "insert into public.posts (author_id, kind, body, place_id, image_path)
                 values ($1::uuid, $2, $3, $4, $5)
                 returning id::text",
            )
            .bind(user.to_string())
            .bind(kind)
            .bind(&post.body)
            .bind(&post.place_id)
            .bind(&post.image_path)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| match sql_state(&e).as_deref() {
                // foreign_key_violation: the only foreign key the caller picks is place_id.
                Some("23503") => StoreError::PlaceNotFound,
                // RLS refused: the promo flag changed between the check and the insert.
                Some("42501") if post.kind == Kind::Promo => StoreError::NotVerifiedBusiness,
                _ => db_error(e),
            })?;
            let text: String = sqlx::query_scalar(ONE_POST_SQL)
                .bind(Some(user.to_string()))
                .bind(id)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            parse(&text)
        })
    }

    fn delete_post(&self, user: Uuid, post_id: Uuid) -> StoreFuture<'_, Option<String>> {
        Box::pin(async move {
            let mut tx = self.begin(Some(user)).await?;
            let row: Option<(String, Option<String>)> = sqlx::query_as(
                "select author_id::text, image_path from public.posts where id = $1::uuid",
            )
            .bind(post_id.to_string())
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
            let Some((author, image_path)) = row else {
                return Err(StoreError::PostNotFound);
            };
            if author != user.to_string() {
                return Err(StoreError::NotPostAuthor);
            }
            let deleted = sqlx::query("delete from public.posts where id = $1::uuid")
                .bind(post_id.to_string())
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            if deleted.rows_affected() != 1 {
                // RLS hid the row although we are its author: never report a delete that did not happen.
                return Err(StoreError::Internal("RLS kept the author's post".into()));
            }
            tx.commit().await.map_err(db_error)?;
            Ok(image_path)
        })
    }

    fn set_like(&self, user: Uuid, post_id: Uuid, liked: bool) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            let mut tx = self.begin(Some(user)).await?;
            post_exists(&mut tx, post_id).await?;
            let sql = if liked {
                "insert into public.post_likes (post_id, user_id) values ($1::uuid, $2::uuid)
                 on conflict do nothing"
            } else {
                "delete from public.post_likes where post_id = $1::uuid and user_id = $2::uuid"
            };
            sqlx::query(sql)
                .bind(post_id.to_string())
                .bind(user.to_string())
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)
        })
    }

    fn add_comment(&self, user: Uuid, post_id: Uuid, body: String) -> StoreFuture<'_, Comment> {
        Box::pin(async move {
            let mut tx = self.begin(Some(user)).await?;
            post_exists(&mut tx, post_id).await?;
            let id: String = sqlx::query_scalar(
                "insert into public.post_comments (post_id, author_id, body)
                 values ($1::uuid, $2::uuid, $3)
                 returning id::text",
            )
            .bind(post_id.to_string())
            .bind(user.to_string())
            .bind(&body)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| match sql_state(&e).as_deref() {
                // The post was deleted between the check and the insert.
                Some("23503") => StoreError::PostNotFound,
                _ => db_error(e),
            })?;
            let text: String = sqlx::query_scalar(ONE_COMMENT_SQL)
                .bind(id)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            parse(&text)
        })
    }

    fn delete_comment(&self, user: Uuid, comment_id: Uuid) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            let mut tx = self.begin(Some(user)).await?;
            let author = author_of(
                &mut tx,
                "select author_id::text from public.post_comments where id = $1::uuid",
                comment_id,
            )
            .await?
            .ok_or(StoreError::CommentNotFound)?;
            if author != user.to_string() {
                return Err(StoreError::NotCommentAuthor);
            }
            let deleted = sqlx::query("delete from public.post_comments where id = $1::uuid")
                .bind(comment_id.to_string())
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
            if deleted.rows_affected() != 1 {
                return Err(StoreError::Internal("RLS kept the author's comment".into()));
            }
            tx.commit().await.map_err(db_error)
        })
    }

    fn mentioned_places(&self, limit: u32) -> StoreFuture<'_, Vec<MentionedPlace>> {
        Box::pin(async move {
            let mut tx = self.begin(None).await?;
            let text: String = sqlx::query_scalar(MENTIONED_SQL)
                .bind(i64::from(limit))
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            parse(&text)
        })
    }

    fn profile(&self, user: Uuid) -> StoreFuture<'_, Profile> {
        Box::pin(async move {
            let mut tx = self.begin(Some(user)).await?;
            let text: Option<String> = sqlx::query_scalar(PROFILE_SQL)
                .bind(user.to_string())
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            parse(&text.ok_or(StoreError::ProfileNotFound)?)
        })
    }
}
