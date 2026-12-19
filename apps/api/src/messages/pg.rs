//! Direct messages in Supabase Postgres.
//!
//! Every call runs in one transaction acting as the caller (`db::begin_as`), so the RLS policy of
//! `supabase/migrations/*_create_direct_messages.sql` decides which messages the caller reads.
//! Writes go only through `private.send_message` and `private.send_trip_invite`, which check who
//! may message whom and copy a trip's name and token; their own SQLSTATEs become `StoreError`.

use chrono::{DateTime, Utc};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    model::{Content, Conversation, InviteSnapshot, Message, PAGE_SIZE, Peer, Thread},
    store::{MessageStore, StoreError, StoreFuture, StoreResult},
};
use crate::db::{Db, begin_as};

pub struct PgMessageStore {
    db: Db,
}

impl PgMessageStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    async fn begin(&self, user: Uuid) -> StoreResult<Transaction<'static, Postgres>> {
        let pool = self.db.pool().ok_or(StoreError::Unavailable)?;
        begin_as(pool, Some(user)).await.map_err(db_error)
    }
}

/// The functions' own codes are their answers (migration header); connection trouble is 503;
/// anything else is a bug or a refusal we did not foresee.
fn db_error(err: sqlx::Error) -> StoreError {
    let state = err
        .as_database_error()
        .and_then(|d| d.code())
        .map(|c| c.into_owned());
    match state.as_deref() {
        Some("ATP04") => return StoreError::ProfileNotFound,
        Some("ATP20") => return StoreError::RecipientNotFound,
        Some("ATP21") => return StoreError::TripNotFound,
        Some("ATP22") => return StoreError::InviteExpired,
        Some("ATP23") => return StoreError::TripFull,
        _ => {}
    }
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

fn internal(what: &str, e: impl std::fmt::Display) -> StoreError {
    StoreError::Internal(format!("decoding {what}: {e}"))
}

fn parse_uuid(text: &str) -> StoreResult<Uuid> {
    Uuid::parse_str(text).map_err(|e| internal("an id", e))
}

fn parse_time(text: &str) -> StoreResult<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .map(|t| t.to_utc())
        .map_err(|e| internal("a timestamp", e))
}

// Every statement is a fixed literal; values reach it only through `.bind()`. sqlx is built
// without its uuid and chrono features, so those travel as text and are cast in SQL.

/// The columns of one message `m`, in the order of `MessageRow`.
macro_rules! message_columns {
    ($m:literal) => {
        concat!(
            $m,
            ".id, ",
            $m,
            ".sender_id::text, ",
            $m,
            ".kind, ",
            $m,
            ".body, ",
            $m,
            ".trip_id::text, ",
            $m,
            ".trip_name, ",
            $m,
            ".invite_token, to_char(",
            $m,
            r#".created_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')"#
        )
    };
}

const CONVERSATIONS_SQL: &str = concat!(
    "select t.other_id::text, t.display_name, t.avatar_path, ",
    message_columns!("t"),
    " from private.message_threads() t"
);

/// `$1` the other user.
const CAN_MESSAGE_SQL: &str = "select private.can_message($1::uuid)";

/// `$1` the other user.
const PEER_SQL: &str = "select id::text, display_name, avatar_path
     from public.profiles where id = $1::uuid";

/// `$1` caller, `$2` other, `$3` before or null, `$4` limit. RLS hides a blocked pair too.
const THREAD_SQL: &str = concat!(
    "select ",
    message_columns!("m"),
    " from public.direct_messages m
     where least(m.sender_id, m.recipient_id) = least($1::uuid, $2::uuid)
       and greatest(m.sender_id, m.recipient_id) = greatest($1::uuid, $2::uuid)
       and ($3::bigint is null or m.id < $3::bigint)
     order by m.id desc
     limit $4"
);

/// `$1` the recipient, `$2` the body.
const SEND_TEXT_SQL: &str = "select private.send_message($1::uuid, $2)";

/// `$1` the recipient, `$2` the trip.
const SEND_INVITE_SQL: &str = "select private.send_trip_invite($1::uuid, $2::uuid)";

/// `$1` the id just sent: the sender reads it through RLS.
const ONE_SQL: &str = concat!(
    "select ",
    message_columns!("m"),
    " from public.direct_messages m where m.id = $1"
);

type MessageRow = (
    i64,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
);

type ConversationRow = (
    String,
    String,
    Option<String>,
    i64,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
);

fn message_from_row(
    (id, sender, kind, body, trip_id, trip_name, token, at): MessageRow,
) -> StoreResult<Message> {
    let content = match (kind.as_str(), body, trip_name, token) {
        ("text", Some(body), _, _) => Content::Text(body),
        ("trip_invite", _, Some(trip_name), Some(token)) => Content::TripInvite(InviteSnapshot {
            trip_id: trip_id.as_deref().map(parse_uuid).transpose()?,
            trip_name,
            token,
        }),
        (kind, ..) => {
            return Err(StoreError::Internal(format!(
                "stored message {id} of kind `{kind}` has an unexpected shape"
            )));
        }
    };
    Ok(Message {
        id,
        sender_id: parse_uuid(&sender)?,
        content,
        created_at: parse_time(&at)?,
    })
}

fn conversation_from_row(
    (other, name, avatar, id, sender, kind, body, trip_id, trip_name, token, at): ConversationRow,
) -> StoreResult<Conversation> {
    Ok(Conversation {
        peer: Peer {
            user_id: parse_uuid(&other)?,
            display_name: name,
            avatar_path: avatar,
        },
        last_message: message_from_row((id, sender, kind, body, trip_id, trip_name, token, at))?,
    })
}

/// The page size plus one, to tell whether there is more.
fn thread_limit() -> i64 {
    i64::try_from(PAGE_SIZE).map_or(i64::MAX, |n| n.saturating_add(1))
}

impl PgMessageStore {
    async fn send(
        &self,
        user: Uuid,
        sql: &'static str,
        other: Uuid,
        arg: String,
    ) -> StoreResult<Message> {
        let mut tx = self.begin(user).await?;
        let (id,): (i64,) = sqlx::query_as(sql)
            .bind(other.to_string())
            .bind(arg)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
        let row: MessageRow = sqlx::query_as(ONE_SQL)
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        message_from_row(row)
    }
}

impl MessageStore for PgMessageStore {
    fn conversations(&self, user: Uuid) -> StoreFuture<'_, Vec<Conversation>> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            let rows: Vec<ConversationRow> = sqlx::query_as(CONVERSATIONS_SQL)
                .fetch_all(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            rows.into_iter().map(conversation_from_row).collect()
        })
    }

    fn thread(&self, user: Uuid, other: Uuid, before: Option<i64>) -> StoreFuture<'_, Thread> {
        Box::pin(async move {
            let mut tx = self.begin(user).await?;
            let (allowed,): (bool,) = sqlx::query_as(CAN_MESSAGE_SQL)
                .bind(other.to_string())
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            if !allowed {
                return Err(StoreError::RecipientNotFound);
            }
            let peer: Option<(String, String, Option<String>)> = sqlx::query_as(PEER_SQL)
                .bind(other.to_string())
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
            let Some((id, display_name, avatar_path)) = peer else {
                return Err(StoreError::RecipientNotFound);
            };
            let rows: Vec<MessageRow> = sqlx::query_as(THREAD_SQL)
                .bind(user.to_string())
                .bind(other.to_string())
                .bind(before)
                .bind(thread_limit())
                .fetch_all(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;

            let has_more = rows.len() > PAGE_SIZE;
            let mut messages = rows
                .into_iter()
                .take(PAGE_SIZE)
                .map(message_from_row)
                .collect::<StoreResult<Vec<_>>>()?;
            messages.reverse();
            Ok(Thread {
                peer: Peer {
                    user_id: parse_uuid(&id)?,
                    display_name,
                    avatar_path,
                },
                messages,
                has_more,
            })
        })
    }

    fn send_text(&self, user: Uuid, other: Uuid, body: String) -> StoreFuture<'_, Message> {
        Box::pin(self.send(user, SEND_TEXT_SQL, other, body))
    }

    fn send_invite(&self, user: Uuid, other: Uuid, trip: Uuid) -> StoreFuture<'_, Message> {
        Box::pin(self.send(user, SEND_INVITE_SQL, other, trip.to_string()))
    }
}
