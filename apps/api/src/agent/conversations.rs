//! The chat history of the planning agent (docs/contract/agent.md sections 4.1, 4.2, 4.6, 4.7;
//! tables `agent_conversations` and `agent_messages`). `PgConversationStore`
//! (`conversations_pg.rs`) in production, `InMemoryConversationStore` in tests (injected with
//! `AppState::with_conversations`). Every call is scoped by the caller's id: a conversation of
//! someone else is `NotFound`, exactly like one that does not exist.

use std::{future::Future, pin::Pin, sync::Mutex};

use chrono::{DateTime, Duration, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// Section 4.6: the list holds at most 50 conversations.
pub const LIST_MAX: usize = 50;
/// Section 4.1: a new conversation is named after the turn's message, cut to 80 characters
/// (the `title` check of the migration counts characters the same way).
pub const TITLE_MAX: usize = 80;
/// The `text` check of `agent_messages`: 1 to 8000 characters.
pub const TEXT_MAX: usize = 8000;
/// Section 4.7: what an assistant message with an empty `text` is stored as.
pub const EMPTY_REPLY_TEXT: &str = "Agent đã trả lời.";
/// The `context_tokens` column is a Postgres `integer`: larger counts are stored as this.
pub const CONTEXT_TOKENS_MAX: u32 = i32::MAX.unsigned_abs();

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConversationError {
    /// No database configured, or it cannot be reached.
    Unavailable,
    /// No conversation with this id belongs to the caller.
    NotFound,
    Internal(String),
}

pub type ConversationResult<T> = Result<T, ConversationError>;
pub type ConversationFuture<'a, T> =
    Pin<Box<dyn Future<Output = ConversationResult<T>> + Send + 'a>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

/// The `kind` column of `agent_messages` (section 4.7 table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    Text,
    Answers,
    /// Section 4.2: what the user kept, pinned and dropped; never sent to the model.
    Selection,
    Question,
    Candidates,
    Schedule,
    /// Section 4.1: the background turn gave no answer; `payload` is `{ type, status }`.
    Error,
}

impl MessageKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Answers => "answers",
            Self::Selection => "selection",
            Self::Question => "question",
            Self::Candidates => "candidates",
            Self::Schedule => "schedule",
            Self::Error => "error",
        }
    }
}

/// A message to append. `payload` is `None` exactly for `kind = text`.
#[derive(Debug, Clone, PartialEq)]
pub struct NewMessage {
    pub role: Role,
    pub kind: MessageKind,
    pub text: String,
    pub payload: Option<Value>,
    /// Section 4.7 `contextTokens`: set only on an assistant reply of a suggest turn.
    pub context_tokens: Option<u32>,
}

impl NewMessage {
    /// An assistant message; an empty text becomes `EMPTY_REPLY_TEXT`, a long one is cut to
    /// `TEXT_MAX` characters, so the row always passes the table's check.
    pub fn assistant(kind: MessageKind, text: &str, payload: Value) -> Self {
        let text = if text.trim().is_empty() {
            EMPTY_REPLY_TEXT.to_string()
        } else {
            text.chars().take(TEXT_MAX).collect()
        };
        Self {
            role: Role::Assistant,
            kind,
            text,
            payload: Some(payload),
            context_tokens: None,
        }
    }

    /// The context the turn used (section 4.1 `context.tokens`), clamped to what the column holds.
    pub fn with_context_tokens(mut self, tokens: Option<u64>) -> Self {
        self.context_tokens = tokens
            .map(|t| u32::try_from(t).map_or(CONTEXT_TOKENS_MAX, |t| t.min(CONTEXT_TOKENS_MAX)));
        self
    }
}

/// Where a turn goes: a conversation of the caller, or a new one with this title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Existing(Uuid),
    New { title: String },
}

/// Section 4.1: the message without leading and trailing spaces, cut to `TITLE_MAX` characters.
pub fn title_of(text: &str) -> String {
    text.trim().chars().take(TITLE_MAX).collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ConversationSummary {
    pub id: Uuid,
    pub title: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct StoredMessage {
    /// Section 4.7 `id`: positive, larger for a later message, shared by every conversation.
    pub id: i64,
    pub role: Role,
    pub kind: MessageKind,
    pub text: String,
    pub payload: Option<Value>,
    pub context_tokens: Option<u32>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Conversation {
    pub id: Uuid,
    pub title: String,
    pub messages: Vec<StoredMessage>,
}

/// What `append` wrote: the conversation, and the id of its last new message (`None` only when
/// no message was given).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Appended {
    pub conversation_id: Uuid,
    pub last_message_id: Option<i64>,
}

pub trait ConversationStore: Send + Sync {
    /// `Ok` when `id` is a conversation of `user` (contract section 2, step 6b).
    fn check(&self, user: Uuid, id: Uuid) -> ConversationFuture<'_, ()>;
    /// Appends `messages` in order, all or none.
    fn append(
        &self,
        user: Uuid,
        target: Target,
        messages: Vec<NewMessage>,
    ) -> ConversationFuture<'_, Appended>;
    /// The caller's conversations, latest message first, at most `limit`.
    fn list(&self, user: Uuid, limit: usize) -> ConversationFuture<'_, Vec<ConversationSummary>>;
    /// One conversation of the caller with its messages in the order they were sent.
    fn get(&self, user: Uuid, id: Uuid) -> ConversationFuture<'_, Conversation>;
}

// ---------- in memory ----------

/// How the in-memory store behaves, to test the failure paths of section 4.1.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Working,
    /// Every call answers `Unavailable`, like a database that cannot be reached.
    Unavailable,
    /// Reads work, every `append` fails with `Internal`.
    FailingWrites,
}

/// Conversations kept in memory, for tests.
#[derive(Default)]
pub struct InMemoryConversationStore {
    mode: Mode,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    conversations: Vec<Row>,
    /// Each message is one millisecond after the previous one, so order is deterministic.
    clock: i64,
    /// The last message id handed out, across every conversation like the identity column.
    last_id: i64,
}

struct Row {
    id: Uuid,
    user: Uuid,
    title: String,
    updated_at: DateTime<Utc>,
    messages: Vec<StoredMessage>,
}

fn ready<'a, T: Send + 'a>(r: ConversationResult<T>) -> ConversationFuture<'a, T> {
    Box::pin(std::future::ready(r))
}

impl Inner {
    fn tick(&mut self) -> DateTime<Utc> {
        self.clock += 1;
        Utc.with_ymd_and_hms(2026, 12, 5, 0, 0, 0)
            .single()
            .unwrap_or_default()
            + Duration::milliseconds(self.clock)
    }

    fn mine(&mut self, user: Uuid, id: Uuid) -> Option<&mut Row> {
        self.conversations
            .iter_mut()
            .find(|c| c.id == id && c.user == user)
    }
}

impl InMemoryConversationStore {
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            inner: Mutex::default(),
        }
    }

    /// Adds a conversation of `user` with a known id and no message, so a test can name it in
    /// a request that requires one (section 4.2 `conversationId`).
    pub fn with_conversation(self, user: Uuid, id: Uuid, title: &str) -> Self {
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let now = inner.tick();
            inner.conversations.push(Row {
                id,
                user,
                title: title.to_string(),
                updated_at: now,
                messages: Vec::new(),
            });
        }
        self
    }

    /// Adds `message` to `user`'s conversation `id`, as `append` would, so a test can start from
    /// a conversation that already holds, say, the agent's `candidates` (section 4.2 step 6c).
    pub fn with_message(self, user: Uuid, id: Uuid, message: NewMessage) -> Self {
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.last_id += 1;
            let stored = StoredMessage {
                id: inner.last_id,
                role: message.role,
                kind: message.kind,
                text: message.text,
                payload: message.payload,
                context_tokens: message.context_tokens,
                created_at: inner.tick(),
            };
            if let Some(row) = inner.mine(user, id) {
                row.updated_at = stored.created_at;
                row.messages.push(stored);
            }
        }
        self
    }

    fn check_mode(&self) -> ConversationResult<()> {
        match self.mode {
            Mode::Unavailable => Err(ConversationError::Unavailable),
            Mode::Working | Mode::FailingWrites => Ok(()),
        }
    }

    fn with_inner<T>(
        &self,
        f: impl FnOnce(&mut Inner) -> ConversationResult<T>,
    ) -> ConversationResult<T> {
        self.check_mode()?;
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut inner)
    }
}

impl ConversationStore for InMemoryConversationStore {
    fn check(&self, user: Uuid, id: Uuid) -> ConversationFuture<'_, ()> {
        ready(self.with_inner(|inner| {
            inner
                .mine(user, id)
                .map(|_| ())
                .ok_or(ConversationError::NotFound)
        }))
    }

    fn append(
        &self,
        user: Uuid,
        target: Target,
        messages: Vec<NewMessage>,
    ) -> ConversationFuture<'_, Appended> {
        if self.mode == Mode::FailingWrites {
            return ready(Err(ConversationError::Internal(
                "writes fail in this test store".into(),
            )));
        }
        ready(self.with_inner(|inner| {
            let id = match target {
                Target::Existing(id) => {
                    inner.mine(user, id).ok_or(ConversationError::NotFound)?;
                    id
                }
                Target::New { title } => {
                    let id = Uuid::new_v4();
                    let now = inner.tick();
                    inner.conversations.push(Row {
                        id,
                        user,
                        title,
                        updated_at: now,
                        messages: Vec::new(),
                    });
                    id
                }
            };
            let stamped: Vec<StoredMessage> = messages
                .into_iter()
                .map(|m| {
                    inner.last_id += 1;
                    StoredMessage {
                        id: inner.last_id,
                        role: m.role,
                        kind: m.kind,
                        text: m.text,
                        payload: m.payload,
                        context_tokens: m.context_tokens,
                        created_at: inner.tick(),
                    }
                })
                .collect();
            let last_message_id = stamped.last().map(|m| m.id);
            let row = inner.mine(user, id).ok_or(ConversationError::NotFound)?;
            if let Some(last) = stamped.last() {
                row.updated_at = last.created_at;
            }
            row.messages.extend(stamped);
            Ok(Appended {
                conversation_id: id,
                last_message_id,
            })
        }))
    }

    fn list(&self, user: Uuid, limit: usize) -> ConversationFuture<'_, Vec<ConversationSummary>> {
        ready(self.with_inner(|inner| {
            let mut out: Vec<ConversationSummary> = inner
                .conversations
                .iter()
                .filter(|c| c.user == user)
                .map(|c| ConversationSummary {
                    id: c.id,
                    title: c.title.clone(),
                    updated_at: c.updated_at,
                })
                .collect();
            out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
            out.truncate(limit);
            Ok(out)
        }))
    }

    fn get(&self, user: Uuid, id: Uuid) -> ConversationFuture<'_, Conversation> {
        ready(self.with_inner(|inner| {
            let row = inner.mine(user, id).ok_or(ConversationError::NotFound)?;
            Ok(Conversation {
                id: row.id,
                title: row.title.clone(),
                messages: row.messages.clone(),
            })
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_reply_is_stored_as_the_fixed_text() {
        let m = NewMessage::assistant(MessageKind::Question, "  ", Value::Null);
        assert_eq!(m.text, EMPTY_REPLY_TEXT);
        let long = "ệ".repeat(TEXT_MAX + 5);
        let m = NewMessage::assistant(MessageKind::Question, &long, Value::Null);
        assert_eq!(m.text.chars().count(), TEXT_MAX);
    }

    #[test]
    fn the_title_is_trimmed_then_cut_by_characters() {
        assert_eq!(title_of("  Mai đi  "), "Mai đi");
        assert_eq!(title_of(&"😀".repeat(90)), "😀".repeat(TITLE_MAX));
    }
}
