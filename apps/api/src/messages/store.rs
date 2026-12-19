//! Where direct messages live. `PgMessageStore` in production, `InMemoryMessageStore` in tests
//! (injected with `AppState::with_messages`, so tests reach no network).

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    pin::Pin,
    sync::Mutex,
};

use chrono::{DateTime, Duration, TimeZone, Utc};
use uuid::Uuid;

use super::model::{Content, Conversation, InviteSnapshot, Message, PAGE_SIZE, Peer, Thread};
use crate::trips::model::MAX_MEMBERS;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// The caller has no `profiles` row.
    ProfileNotFound,
    /// Section 1: the caller may not message `{userId}` (no account, a block, or not allowed).
    RecipientNotFound,
    /// No such trip, or the caller is not a member.
    TripNotFound,
    /// The trip's current invite link has expired.
    InviteExpired,
    /// The trip has `MAX_MEMBERS` members.
    TripFull,
    /// No database configured, or it cannot be reached.
    Unavailable,
    Internal(String),
}

pub type StoreResult<T> = Result<T, StoreError>;
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = StoreResult<T>> + Send + 'a>>;

/// Every call acts as `user`, who is always the sender of what is written and one side of what
/// is read.
pub trait MessageStore: Send + Sync {
    /// Section 4.1: newest conversation first, at most `PAGE_SIZE`, none with a block.
    fn conversations(&self, user: Uuid) -> StoreFuture<'_, Vec<Conversation>>;
    /// Section 4.2: up to `PAGE_SIZE` messages with an id below `before`, oldest first.
    fn thread(&self, user: Uuid, other: Uuid, before: Option<i64>) -> StoreFuture<'_, Thread>;
    /// Section 4.3.
    fn send_text(&self, user: Uuid, other: Uuid, body: String) -> StoreFuture<'_, Message>;
    /// Section 4.4: the trip's name and current token are copied by the store.
    fn send_invite(&self, user: Uuid, other: Uuid, trip: Uuid) -> StoreFuture<'_, Message>;
}

#[derive(Debug, Clone)]
struct StoredTrip {
    name: String,
    token: String,
    expired: bool,
    members: Vec<Uuid>,
}

/// Messages kept in memory, for tests. Follows the rules of
/// `supabase/migrations/*_create_direct_messages.sql`.
#[derive(Default)]
pub struct InMemoryMessageStore {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// Accounts that have a `profiles` row.
    accounts: HashMap<Uuid, Peer>,
    /// Who has a public travel profile.
    public: HashSet<Uuid>,
    /// (blocker, blocked).
    blocks: HashSet<(Uuid, Uuid)>,
    trips: HashMap<Uuid, StoredTrip>,
    /// In the order sent, with each recipient; `id` is the position plus one.
    messages: Vec<Stored>,
    /// Each write is one millisecond after the previous one.
    clock: i64,
}

struct Stored {
    message: Message,
    recipient: Uuid,
}

impl Stored {
    /// The other side of this message when `user` is one of its two sides.
    fn other_side(&self, user: Uuid) -> Option<Uuid> {
        if self.message.sender_id == user {
            Some(self.recipient)
        } else if self.recipient == user {
            Some(self.message.sender_id)
        } else {
            None
        }
    }
}

impl Inner {
    fn tick(&mut self) -> DateTime<Utc> {
        self.clock += 1;
        Utc.timestamp_opt(1_797_638_400, 0) // 2026-12-19T00:00:00Z
            .single()
            .unwrap_or_default()
            + Duration::milliseconds(self.clock)
    }

    fn blocked_between(&self, a: Uuid, b: Uuid) -> bool {
        self.blocks.contains(&(a, b)) || self.blocks.contains(&(b, a))
    }

    /// `private.can_message`.
    fn can_message(&self, user: Uuid, other: Uuid) -> bool {
        if user == other || !self.accounts.contains_key(&other) || self.blocked_between(user, other)
        {
            return false;
        }
        let talked = self
            .messages
            .iter()
            .any(|m| m.other_side(user) == Some(other));
        talked || (self.public.contains(&user) && self.public.contains(&other))
    }

    fn check_sender(&self, user: Uuid, other: Uuid) -> StoreResult<()> {
        if !self.accounts.contains_key(&user) {
            return Err(StoreError::ProfileNotFound);
        }
        if !self.can_message(user, other) {
            return Err(StoreError::RecipientNotFound);
        }
        Ok(())
    }

    fn push(&mut self, user: Uuid, other: Uuid, content: Content) -> Message {
        let created_at = self.tick();
        let id = i64::try_from(self.messages.len()).unwrap_or(i64::MAX - 1) + 1;
        let message = Message {
            id,
            sender_id: user,
            content,
            created_at,
        };
        self.messages.push(Stored {
            message: message.clone(),
            recipient: other,
        });
        message
    }
}

impl InMemoryMessageStore {
    /// Registers an account the way sign-up creates its `profiles` row.
    pub fn insert_account(&self, user: Uuid, display_name: &str) {
        self.lock().accounts.insert(
            user,
            Peer {
                user_id: user,
                display_name: display_name.to_string(),
                avatar_path: None,
            },
        );
    }

    /// Turns a public travel profile on or off (companions.md 4.1).
    pub fn set_public(&self, user: Uuid, is_public: bool) {
        let mut inner = self.lock();
        if is_public {
            inner.public.insert(user);
        } else {
            inner.public.remove(&user);
        }
    }

    /// `blocker` blocks `blocked` (companions.md 4.4).
    pub fn block(&self, blocker: Uuid, blocked: Uuid) {
        self.lock().blocks.insert((blocker, blocked));
    }

    pub fn unblock(&self, blocker: Uuid, blocked: Uuid) {
        self.lock().blocks.remove(&(blocker, blocked));
    }

    /// A trip with these members and this invite token; `expired` is the state of its link.
    pub fn insert_trip(
        &self,
        trip: Uuid,
        name: &str,
        token: &str,
        expired: bool,
        members: &[Uuid],
    ) {
        self.lock().trips.insert(
            trip,
            StoredTrip {
                name: name.to_string(),
                token: token.to_string(),
                expired,
                members: members.to_vec(),
            },
        );
    }

    /// Deletes a trip: invites sent for it keep their name and token, and lose the trip id.
    pub fn delete_trip(&self, trip: Uuid) {
        let mut inner = self.lock();
        inner.trips.remove(&trip);
        for m in &mut inner.messages {
            if let Content::TripInvite(i) = &mut m.message.content
                && i.trip_id == Some(trip)
            {
                i.trip_id = None;
            }
        }
    }

    /// Every stored message, blocked or not, as the table holds them.
    pub fn stored(&self) -> Vec<Message> {
        self.lock()
            .messages
            .iter()
            .map(|m| m.message.clone())
            .collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl MessageStore for InMemoryMessageStore {
    fn conversations(&self, user: Uuid) -> StoreFuture<'_, Vec<Conversation>> {
        Box::pin(async move {
            let inner = self.lock();
            let mut latest: HashMap<Uuid, &Message> = HashMap::new();
            for m in &inner.messages {
                if let Some(other) = m.other_side(user) {
                    latest.insert(other, &m.message);
                }
            }
            let mut list: Vec<Conversation> = latest
                .into_iter()
                .filter(|(other, _)| !inner.blocked_between(user, *other))
                .filter_map(|(other, m)| {
                    Some(Conversation {
                        peer: inner.accounts.get(&other)?.clone(),
                        last_message: m.clone(),
                    })
                })
                .collect();
            list.sort_by_key(|c| std::cmp::Reverse(c.last_message.id));
            list.truncate(PAGE_SIZE);
            Ok(list)
        })
    }

    fn thread(&self, user: Uuid, other: Uuid, before: Option<i64>) -> StoreFuture<'_, Thread> {
        Box::pin(async move {
            let inner = self.lock();
            if !inner.can_message(user, other) {
                return Err(StoreError::RecipientNotFound);
            }
            let peer = inner
                .accounts
                .get(&other)
                .cloned()
                .ok_or(StoreError::RecipientNotFound)?;
            let mut newest_first: Vec<Message> = inner
                .messages
                .iter()
                .rev()
                .filter(|m| m.other_side(user) == Some(other))
                .map(|m| &m.message)
                .filter(|m| before.is_none_or(|b| m.id < b))
                .take(PAGE_SIZE + 1)
                .cloned()
                .collect();
            let has_more = newest_first.len() > PAGE_SIZE;
            newest_first.truncate(PAGE_SIZE);
            newest_first.reverse();
            Ok(Thread {
                peer,
                messages: newest_first,
                has_more,
            })
        })
    }

    fn send_text(&self, user: Uuid, other: Uuid, body: String) -> StoreFuture<'_, Message> {
        Box::pin(async move {
            let mut inner = self.lock();
            inner.check_sender(user, other)?;
            Ok(inner.push(user, other, Content::Text(body)))
        })
    }

    fn send_invite(&self, user: Uuid, other: Uuid, trip: Uuid) -> StoreFuture<'_, Message> {
        Box::pin(async move {
            let mut inner = self.lock();
            inner.check_sender(user, other)?;
            let stored = inner
                .trips
                .get(&trip)
                .filter(|t| t.members.contains(&user))
                .ok_or(StoreError::TripNotFound)?;
            if stored.expired {
                return Err(StoreError::InviteExpired);
            }
            // Contract 4.4 step 11: a recipient already in the trip still gets the invite.
            if stored.members.len() >= MAX_MEMBERS && !stored.members.contains(&other) {
                return Err(StoreError::TripFull);
            }
            let snapshot = InviteSnapshot {
                trip_id: Some(trip),
                trip_name: stored.name.clone(),
                token: stored.token.clone(),
            };
            Ok(inner.push(user, other, Content::TripInvite(snapshot)))
        })
    }
}
