//! Where trips live. `PgTripStore` in production, `InMemoryTripStore` in tests (injected with
//! `AppState::with_trips`, so tests reach no network).
//!
//! Every call acts as `user`. Inside one call the checks run in the contract's order:
//! membership (`TripNotFound`, the same for a stranger and for no trip) before ownership or
//! whose cap it is.

use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use super::model::{Invite, LIST_LIMIT, MAX_MEMBERS, Member, NewTrip, Trip, TripPatch};

/// How long an invite link works (contract section 3).
pub const INVITE_DAYS: i64 = 7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// No such trip, or the caller is not one of its members.
    TripNotFound,
    /// A member who is not the owner changed the trip or its invite.
    NotOwner,
    /// A member set someone else's cap.
    NotOwnCap,
    /// The account has no `profiles` row.
    ProfileNotFound,
    /// No trip's current invite has this token.
    InviteNotFound,
    InviteExpired,
    TripFull,
    /// The user named by a removal or a handover is not a member (4.8, 4.9).
    MemberNotFound,
    /// The owner tried to leave their own trip (4.8).
    OwnerCannotLeave,
    /// No database configured, or it cannot be reached.
    Unavailable,
    Internal(String),
}

pub type StoreResult<T> = Result<T, StoreError>;
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = StoreResult<T>> + Send + 'a>>;

pub trait TripStore: Send + Sync {
    /// 4.1: the caller owns the new trip and is its only member.
    fn create(&self, user: Uuid, input: NewTrip) -> StoreFuture<'_, Trip>;
    /// 4.2: the caller's trips, newest first, at most `LIST_LIMIT`.
    fn list(&self, user: Uuid) -> StoreFuture<'_, Vec<Trip>>;
    /// 4.3
    fn get(&self, user: Uuid, trip: Uuid) -> StoreFuture<'_, Trip>;
    /// 4.4: owner only.
    fn update(&self, user: Uuid, trip: Uuid, patch: TripPatch) -> StoreFuture<'_, Trip>;
    /// 4.5: `target` must be the caller.
    fn set_cap(
        &self,
        user: Uuid,
        trip: Uuid,
        target: Uuid,
        cap_vnd: Option<i64>,
    ) -> StoreFuture<'_, Trip>;
    /// 4.6: owner only; the old token stops working.
    fn new_invite(&self, user: Uuid, trip: Uuid) -> StoreFuture<'_, Trip>;
    /// 4.7
    fn join(&self, user: Uuid, token: String) -> StoreFuture<'_, Trip>;
    /// 4.8: `target` is the caller, who leaves (`None`: they can no longer read the trip), or
    /// another member, whom the owner removes (`Some` trip afterwards). Either way the
    /// itineraries that member saved into the trip are deleted with them.
    fn remove(&self, user: Uuid, trip: Uuid, target: Uuid) -> StoreFuture<'_, Option<Trip>>;
    /// 4.9: owner only; `target` must be a member.
    fn transfer(&self, user: Uuid, trip: Uuid, target: Uuid) -> StoreFuture<'_, Trip>;
    /// 4.10: owner only; the trip's members, invite and itineraries go with it.
    fn delete(&self, user: Uuid, trip: Uuid) -> StoreFuture<'_, ()>;
}

pub type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

/// 32 random bytes as unpadded base64url: 43 characters, like `private.new_invite_token()`.
fn random_token() -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bytes = Vec::with_capacity(32);
    bytes.extend_from_slice(Uuid::new_v4().as_bytes());
    bytes.extend_from_slice(Uuid::new_v4().as_bytes());
    let mut out = String::with_capacity(43);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in bytes {
        acc = (acc << 8) | u32::from(b);
        bits += 8;
        while bits >= 6 {
            bits -= 6;
            out.push(char::from(ALPHABET[((acc >> bits) & 63) as usize]));
        }
    }
    if bits > 0 {
        out.push(char::from(ALPHABET[((acc << (6 - bits)) & 63) as usize]));
    }
    out
}

struct Stored {
    trip: Trip,
    /// Kept after it expires, so 4.7 can tell `invite-expired` from `invite-not-found`.
    invite: Invite,
    /// Creation order, to break ties in `created_at`.
    seq: u64,
}

#[derive(Default)]
struct Inner {
    /// Accounts with a `profiles` row, and their display names.
    accounts: HashMap<Uuid, String>,
    /// `profiles.avatar_path` of the accounts that have a picture.
    avatars: HashMap<Uuid, String>,
    trips: HashMap<Uuid, Stored>,
    seq: u64,
}

/// Trips kept in memory, for tests. Follows the rules of
/// `supabase/migrations/*_create_trips.sql` (pgTAP covers the real ones).
pub struct InMemoryTripStore {
    inner: Mutex<Inner>,
    clock: Clock,
}

impl Default for InMemoryTripStore {
    fn default() -> Self {
        Self::with_clock(Arc::new(Utc::now))
    }
}

impl InMemoryTripStore {
    pub fn with_clock(clock: Clock) -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            clock,
        }
    }

    /// Registers an account the way sign-up creates its `profiles` row.
    pub fn insert_account(&self, user: Uuid, display_name: &str) {
        self.lock().accounts.insert(user, display_name.to_string());
    }

    /// Sets or clears an account's picture, as updating `profiles.avatar_path` would. Every
    /// trip shows it at once, as the database's join does.
    pub fn set_avatar(&self, user: Uuid, path: Option<&str>) {
        let mut inner = self.lock();
        match path {
            Some(p) => inner.avatars.insert(user, p.to_string()),
            None => inner.avatars.remove(&user),
        };
        for stored in inner.trips.values_mut() {
            for m in stored.trip.members.iter_mut().filter(|m| m.user_id == user) {
                m.avatar_path = path.map(str::to_string);
            }
        }
    }

    /// Takes `user` out of `trip`, as deleting their `trip_members` row would, with no checks.
    /// For tests that need a former member without going through 4.8.
    pub fn remove_member(&self, trip: Uuid, user: Uuid) {
        if let Some(stored) = self.lock().trips.get_mut(&trip) {
            stored.trip.members.retain(|m| m.user_id != user);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn fresh_invite(&self) -> Invite {
        Invite {
            token: random_token(),
            expires_at: (self.clock)() + Duration::days(INVITE_DAYS),
        }
    }

    /// The trip as `user` sees it, with an expired invite hidden.
    fn visible(&self, stored: &Stored) -> Trip {
        let mut trip = stored.trip.clone();
        trip.invite = (stored.invite.expires_at > (self.clock)()).then(|| stored.invite.clone());
        trip
    }
}

/// Membership first: a stranger cannot tell the trip exists.
fn member_trip(inner: &mut Inner, user: Uuid, trip: Uuid) -> StoreResult<&mut Stored> {
    inner
        .trips
        .get_mut(&trip)
        .filter(|s| s.trip.is_member(user))
        .ok_or(StoreError::TripNotFound)
}

impl TripStore for InMemoryTripStore {
    fn create(&self, user: Uuid, input: NewTrip) -> StoreFuture<'_, Trip> {
        Box::pin(async move {
            let invite = self.fresh_invite();
            let mut inner = self.lock();
            let display_name = inner
                .accounts
                .get(&user)
                .cloned()
                .ok_or(StoreError::ProfileNotFound)?;
            inner.seq += 1;
            let trip = Trip {
                id: Uuid::new_v4(),
                name: input.name,
                owner_id: user,
                budget_vnd: input.budget_vnd,
                members: vec![Member {
                    user_id: user,
                    display_name,
                    avatar_path: inner.avatars.get(&user).cloned(),
                    cap_vnd: None,
                }],
                invite: None,
                created_at: (self.clock)(),
            };
            let stored = Stored {
                trip,
                invite,
                seq: inner.seq,
            };
            let view = self.visible(&stored);
            inner.trips.insert(view.id, stored);
            Ok(view)
        })
    }

    fn list(&self, user: Uuid) -> StoreFuture<'_, Vec<Trip>> {
        Box::pin(async move {
            let inner = self.lock();
            let mut mine: Vec<&Stored> = inner
                .trips
                .values()
                .filter(|s| s.trip.is_member(user))
                .collect();
            mine.sort_by_key(|s| std::cmp::Reverse((s.trip.created_at, s.seq)));
            Ok(mine
                .into_iter()
                .take(usize::try_from(LIST_LIMIT).unwrap_or(usize::MAX))
                .map(|s| self.visible(s))
                .collect())
        })
    }

    fn get(&self, user: Uuid, trip: Uuid) -> StoreFuture<'_, Trip> {
        Box::pin(async move {
            let mut inner = self.lock();
            let stored = member_trip(&mut inner, user, trip)?;
            Ok(self.visible(stored))
        })
    }

    fn update(&self, user: Uuid, trip: Uuid, patch: TripPatch) -> StoreFuture<'_, Trip> {
        Box::pin(async move {
            let mut inner = self.lock();
            let stored = member_trip(&mut inner, user, trip)?;
            if stored.trip.owner_id != user {
                return Err(StoreError::NotOwner);
            }
            if let Some(name) = patch.name {
                stored.trip.name = name;
            }
            if let Some(budget) = patch.budget_vnd {
                stored.trip.budget_vnd = budget;
            }
            Ok(self.visible(stored))
        })
    }

    fn set_cap(
        &self,
        user: Uuid,
        trip: Uuid,
        target: Uuid,
        cap_vnd: Option<i64>,
    ) -> StoreFuture<'_, Trip> {
        Box::pin(async move {
            let mut inner = self.lock();
            let stored = member_trip(&mut inner, user, trip)?;
            if target != user {
                return Err(StoreError::NotOwnCap);
            }
            if let Some(me) = stored.trip.members.iter_mut().find(|m| m.user_id == user) {
                me.cap_vnd = cap_vnd;
            }
            Ok(self.visible(stored))
        })
    }

    fn new_invite(&self, user: Uuid, trip: Uuid) -> StoreFuture<'_, Trip> {
        Box::pin(async move {
            let invite = self.fresh_invite();
            let mut inner = self.lock();
            let stored = member_trip(&mut inner, user, trip)?;
            if stored.trip.owner_id != user {
                return Err(StoreError::NotOwner);
            }
            stored.invite = invite;
            Ok(self.visible(stored))
        })
    }

    fn join(&self, user: Uuid, token: String) -> StoreFuture<'_, Trip> {
        Box::pin(async move {
            let now = (self.clock)();
            let mut inner = self.lock();
            // 6. profile, 7. token, 8. expiry, 9. already in, 10. room left.
            let display_name = inner
                .accounts
                .get(&user)
                .cloned()
                .ok_or(StoreError::ProfileNotFound)?;
            let avatar_path = inner.avatars.get(&user).cloned();
            let stored = inner
                .trips
                .values_mut()
                .find(|s| s.invite.token == token)
                .ok_or(StoreError::InviteNotFound)?;
            if stored.invite.expires_at <= now {
                return Err(StoreError::InviteExpired);
            }
            if !stored.trip.is_member(user) {
                if stored.trip.members.len() >= MAX_MEMBERS {
                    return Err(StoreError::TripFull);
                }
                stored.trip.members.push(Member {
                    user_id: user,
                    display_name,
                    avatar_path,
                    cap_vnd: None,
                });
            }
            Ok(self.visible(stored))
        })
    }

    fn remove(&self, user: Uuid, trip: Uuid, target: Uuid) -> StoreFuture<'_, Option<Trip>> {
        Box::pin(async move {
            let mut inner = self.lock();
            let stored = member_trip(&mut inner, user, trip)?;
            let owner = stored.trip.owner_id;
            if target == user {
                if owner == user {
                    return Err(StoreError::OwnerCannotLeave);
                }
                stored.trip.members.retain(|m| m.user_id != user);
                return Ok(None);
            }
            if owner != user {
                return Err(StoreError::NotOwner);
            }
            if !stored.trip.is_member(target) {
                return Err(StoreError::MemberNotFound);
            }
            stored.trip.members.retain(|m| m.user_id != target);
            Ok(Some(self.visible(stored)))
        })
    }

    fn transfer(&self, user: Uuid, trip: Uuid, target: Uuid) -> StoreFuture<'_, Trip> {
        Box::pin(async move {
            let mut inner = self.lock();
            let stored = member_trip(&mut inner, user, trip)?;
            if stored.trip.owner_id != user {
                return Err(StoreError::NotOwner);
            }
            if !stored.trip.is_member(target) {
                return Err(StoreError::MemberNotFound);
            }
            stored.trip.owner_id = target;
            Ok(self.visible(stored))
        })
    }

    fn delete(&self, user: Uuid, trip: Uuid) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            let mut inner = self.lock();
            if member_trip(&mut inner, user, trip)?.trip.owner_id != user {
                return Err(StoreError::NotOwner);
            }
            inner.trips.remove(&trip);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_43_base64url_characters_and_differ() {
        let (a, b) = (random_token(), random_token());
        assert_eq!(a.len(), 43);
        assert!(
            a.bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        );
        assert_ne!(a, b);
    }
}
