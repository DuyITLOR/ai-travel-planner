//! The agent's chat history in Supabase Postgres (`supabase/migrations/*_create_agent_conversations.sql`).
//!
//! Writes go through the pool as the tables' owner, because the migration grants
//! `authenticated` no INSERT on messages: only the api may record what the model said. RLS
//! does not apply to the owner, so every write statement carries `user_id = <caller>` itself.
//! Reads switch to the caller's `authenticated` role first, like `posts::pg`, so RLS checks
//! them a second time beside their own `user_id` filter.

use serde::de::DeserializeOwned;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::conversations::{
    Appended, Conversation, ConversationError, ConversationFuture, ConversationResult,
    ConversationStore, ConversationSummary, NewMessage, StoredMessage, Target,
};
use crate::db::Db;

pub struct PgConversationStore {
    db: Db,
}

impl PgConversationStore {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// A transaction as the pool's role (the tables' owner), for writes.
    async fn begin_owner(&self) -> ConversationResult<Transaction<'static, Postgres>> {
        let pool = self.db.pool().ok_or(ConversationError::Unavailable)?;
        pool.begin().await.map_err(db_error)
    }

    /// A transaction acting as `user` under RLS, for reads.
    async fn begin_as(&self, user: Uuid) -> ConversationResult<Transaction<'static, Postgres>> {
        let mut tx = self.begin_owner().await?;
        let claims = json!({ "sub": user.to_string(), "role": "authenticated" });
        sqlx::query(
            "select set_config('role', 'authenticated', true), set_config('request.jwt.claims', $1, true)",
        )
        .bind(claims.to_string())
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        Ok(tx)
    }
}

/// Connection trouble is 503; anything else is a bug.
fn db_error(err: sqlx::Error) -> ConversationError {
    match err {
        sqlx::Error::PoolTimedOut
        | sqlx::Error::PoolClosed
        | sqlx::Error::Io(_)
        | sqlx::Error::Tls(_) => {
            tracing::error!(%err, "database unreachable");
            ConversationError::Unavailable
        }
        other => ConversationError::Internal(other.to_string()),
    }
}

fn parse<T: DeserializeOwned>(text: &str) -> ConversationResult<T> {
    serde_json::from_str(text)
        .map_err(|e| ConversationError::Internal(format!("decoding a row: {e}")))
}

// Values reach the SQL only through `.bind()`; the statements are fixed literals.

/// `$1` conversation id, `$2` caller.
const OWNED_SQL: &str = "select id::text from public.agent_conversations
     where id = $1::uuid and user_id = $2::uuid";

/// `$1` conversation id, `$2` caller: locks the row so the turn lands in one piece.
const OWNED_FOR_UPDATE_SQL: &str = "select id::text from public.agent_conversations
     where id = $1::uuid and user_id = $2::uuid
     for update";

/// `$1` caller, `$2` title.
const CREATE_SQL: &str = "insert into public.agent_conversations (user_id, title)
     values ($1::uuid, $2)
     returning id::text";

/// `$1` conversation, `$2` role, `$3` kind, `$4` text, `$5` payload as JSON text or null,
/// `$6` caller, `$7` context tokens or null. Inserts nothing unless the conversation is the
/// caller's; returns the new message's id.
const INSERT_MESSAGE_SQL: &str = "insert into public.agent_messages
       (conversation_id, role, kind, text, payload, context_tokens)
     select c.id, $2, $3, $4, $5::jsonb, $7
     from public.agent_conversations c
     where c.id = $1::uuid and c.user_id = $6::uuid
     returning id";

/// `$1` caller, `$2` limit.
const LIST_SQL: &str = r#"select coalesce(json_agg(json_build_object(
       'id', c.id, 'title', c.title,
       'updated_at', to_char(c.updated_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'))
       order by c.updated_at desc, c.id), '[]'::json)::text
     from (select * from public.agent_conversations
           where user_id = $1::uuid
           order by updated_at desc, id
           limit $2) c"#;

/// `$1` conversation id, `$2` caller.
const TITLE_SQL: &str = "select title from public.agent_conversations
     where id = $1::uuid and user_id = $2::uuid";

/// `$1` conversation id, `$2` caller.
const MESSAGES_SQL: &str = r#"select coalesce(json_agg(json_build_object(
       'id', m.id, 'role', m.role, 'kind', m.kind, 'text', m.text, 'payload', m.payload,
       'context_tokens', m.context_tokens,
       'created_at', to_char(m.created_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'))
       order by m.id), '[]'::json)::text
     from public.agent_messages m
     join public.agent_conversations c on c.id = m.conversation_id
     where m.conversation_id = $1::uuid and c.user_id = $2::uuid"#;

impl ConversationStore for PgConversationStore {
    fn check(&self, user: Uuid, id: Uuid) -> ConversationFuture<'_, ()> {
        Box::pin(async move {
            let mut tx = self.begin_as(user).await?;
            let found: Option<String> = sqlx::query_scalar(OWNED_SQL)
                .bind(id.to_string())
                .bind(user.to_string())
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            found.map(|_| ()).ok_or(ConversationError::NotFound)
        })
    }

    fn append(
        &self,
        user: Uuid,
        target: Target,
        messages: Vec<NewMessage>,
    ) -> ConversationFuture<'_, Appended> {
        Box::pin(async move {
            let mut payloads = Vec::with_capacity(messages.len());
            for m in &messages {
                let text = m
                    .payload
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(|e| ConversationError::Internal(format!("encoding a payload: {e}")))?;
                payloads.push(text);
            }

            let mut tx = self.begin_owner().await?;
            let id: String = match target {
                Target::Existing(id) => sqlx::query_scalar(OWNED_FOR_UPDATE_SQL)
                    .bind(id.to_string())
                    .bind(user.to_string())
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(db_error)?
                    .ok_or(ConversationError::NotFound)?,
                Target::New { title } => sqlx::query_scalar(CREATE_SQL)
                    .bind(user.to_string())
                    .bind(title)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(db_error)?,
            };
            let mut last_message_id = None;
            for (m, payload) in messages.iter().zip(payloads) {
                // `CONTEXT_TOKENS_MAX` keeps the count within `integer`.
                let tokens = m
                    .context_tokens
                    .map(|t| i32::try_from(t).unwrap_or(i32::MAX));
                let inserted: Option<i64> = sqlx::query_scalar(INSERT_MESSAGE_SQL)
                    .bind(&id)
                    .bind(m.role.as_str())
                    .bind(m.kind.as_str())
                    .bind(&m.text)
                    .bind(payload)
                    .bind(user.to_string())
                    .bind(tokens)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(db_error)?;
                let Some(message_id) = inserted else {
                    // The transaction is dropped, not committed: no half turn is kept.
                    return Err(ConversationError::NotFound);
                };
                last_message_id = Some(message_id);
            }
            tx.commit().await.map_err(db_error)?;
            let conversation_id = Uuid::parse_str(&id)
                .map_err(|e| ConversationError::Internal(format!("decoding an id: {e}")))?;
            Ok(Appended {
                conversation_id,
                last_message_id,
            })
        })
    }

    fn list(&self, user: Uuid, limit: usize) -> ConversationFuture<'_, Vec<ConversationSummary>> {
        Box::pin(async move {
            let limit = i64::try_from(limit).unwrap_or(i64::MAX);
            let mut tx = self.begin_as(user).await?;
            let text: String = sqlx::query_scalar(LIST_SQL)
                .bind(user.to_string())
                .bind(limit)
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            parse(&text)
        })
    }

    fn get(&self, user: Uuid, id: Uuid) -> ConversationFuture<'_, Conversation> {
        Box::pin(async move {
            let mut tx = self.begin_as(user).await?;
            let title: Option<String> = sqlx::query_scalar(TITLE_SQL)
                .bind(id.to_string())
                .bind(user.to_string())
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
            let Some(title) = title else {
                return Err(ConversationError::NotFound);
            };
            let text: String = sqlx::query_scalar(MESSAGES_SQL)
                .bind(id.to_string())
                .bind(user.to_string())
                .fetch_one(&mut *tx)
                .await
                .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            let messages: Vec<StoredMessage> = parse(&text)?;
            Ok(Conversation {
                id,
                title,
                messages,
            })
        })
    }
}
