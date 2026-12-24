//! Where planning sessions live. `PgSessionStore` in production, `InMemorySessionStore` in tests
//! (injected with `AppState::with_sessions`, so tests reach no network).

use std::{collections::HashMap, future::Future, pin::Pin, sync::Mutex};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::{Closing, ListedSession, Mode, Session, elapsed_ms};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    /// The caller has no `profiles` row to attach a session to.
    ProfileNotFound,
    /// No database configured, or it cannot be reached.
    Unavailable,
    Internal(String),
}

pub type SessionResult<T> = Result<T, SessionError>;
pub type SessionFuture<'a, T> = Pin<Box<dyn Future<Output = SessionResult<T>> + Send + 'a>>;

/// Every call but `list` acts for `user` and touches only `user`'s own sessions; a closed session
/// is never counted into or closed again (itineraries.md 3.2 "Phiên lập lịch").
pub trait SessionStore: Send + Sync {
    /// A new open session opened at `at`.
    fn open(&self, user: Uuid, mode: Option<Mode>, at: DateTime<Utc>)
    -> SessionFuture<'_, Session>;
    /// The caller's session `id` while it is open.
    fn open_session(&self, user: Uuid, id: Uuid) -> SessionFuture<'_, Option<Session>>;
    /// One more `POST /itineraries/check` with `violations` violations; `false` when `id` is not
    /// an open session of the caller.
    fn count_check(&self, user: Uuid, id: Uuid, violations: i64) -> SessionFuture<'_, bool>;
    /// One more `422 plan-rejected` that blocked `violations` violations; `false` as above.
    fn count_rejected(&self, user: Uuid, id: Uuid, violations: i64) -> SessionFuture<'_, bool>;
    /// Closes the caller's open session `id`; `None` when it is not one. `elapsed_ms` is
    /// `closing.saved_at` minus `opened_at`, in the same atomic step.
    fn close(&self, user: Uuid, id: Uuid, closing: Closing) -> SessionFuture<'_, Option<Session>>;
    /// Admin.md 5.17: sessions opened from `from` to `to`, newest first, at most `limit`.
    fn list(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        limit: i64,
    ) -> SessionFuture<'_, Vec<ListedSession>>;
}

/// Sessions kept in memory, for tests. Follows `supabase/migrations/*_pa5_scope.sql`.
#[derive(Default)]
pub struct InMemorySessionStore {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    sessions: Vec<Session>,
    /// `profiles.display_name` of the accounts that set one.
    names: HashMap<Uuid, String>,
}

impl InMemorySessionStore {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sets the `display_name` 5.17 shows as `userName`.
    pub fn insert_name(&self, user: Uuid, name: &str) {
        self.lock().names.insert(user, name.to_string());
    }

    /// Session `id` as stored, whoever it belongs to.
    pub fn get(&self, id: Uuid) -> Option<Session> {
        self.lock().sessions.iter().find(|s| s.id == id).cloned()
    }

    /// Applies `change` to the caller's open session `id`; `false` when there is none.
    fn update(&self, user: Uuid, id: Uuid, change: impl FnOnce(&mut Session)) -> bool {
        let mut inner = self.lock();
        match inner
            .sessions
            .iter_mut()
            .find(|s| s.id == id && s.user == user && s.saved_at.is_none())
        {
            Some(session) => {
                change(session);
                true
            }
            None => false,
        }
    }
}

fn ready<'a, T: Send + 'a>(r: SessionResult<T>) -> SessionFuture<'a, T> {
    Box::pin(std::future::ready(r))
}

impl SessionStore for InMemorySessionStore {
    fn open(
        &self,
        user: Uuid,
        mode: Option<Mode>,
        at: DateTime<Utc>,
    ) -> SessionFuture<'_, Session> {
        let session = Session {
            id: Uuid::new_v4(),
            user,
            mode,
            opened_at: at,
            saved_at: None,
            itinerary_id: None,
            conversation_id: None,
            edits: None,
            checks_with_violations: 0,
            violations_seen: 0,
            rejected_saves: 0,
            violations_blocked: 0,
            agent_violations_blocked: 0,
            elapsed_ms: None,
        };
        self.lock().sessions.push(session.clone());
        ready(Ok(session))
    }

    fn open_session(&self, user: Uuid, id: Uuid) -> SessionFuture<'_, Option<Session>> {
        let found = self
            .lock()
            .sessions
            .iter()
            .find(|s| s.id == id && s.user == user && s.saved_at.is_none())
            .cloned();
        ready(Ok(found))
    }

    fn count_check(&self, user: Uuid, id: Uuid, violations: i64) -> SessionFuture<'_, bool> {
        ready(Ok(self.update(user, id, |s| {
            s.checks_with_violations = s.checks_with_violations.saturating_add(1);
            s.violations_seen = s.violations_seen.saturating_add(violations);
        })))
    }

    fn count_rejected(&self, user: Uuid, id: Uuid, violations: i64) -> SessionFuture<'_, bool> {
        ready(Ok(self.update(user, id, |s| {
            s.rejected_saves = s.rejected_saves.saturating_add(1);
            s.violations_blocked = s.violations_blocked.saturating_add(violations);
        })))
    }

    fn close(&self, user: Uuid, id: Uuid, closing: Closing) -> SessionFuture<'_, Option<Session>> {
        let mut closed = None;
        self.update(user, id, |s| {
            s.mode = Some(closing.mode);
            s.saved_at = Some(closing.saved_at);
            s.itinerary_id = Some(closing.itinerary_id);
            s.conversation_id = closing.conversation_id;
            s.edits = Some(closing.edits);
            s.agent_violations_blocked = closing.agent_violations_blocked;
            s.elapsed_ms = Some(elapsed_ms(s.opened_at, closing.saved_at));
            closed = Some(s.clone());
        });
        ready(Ok(closed))
    }

    fn list(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        limit: i64,
    ) -> SessionFuture<'_, Vec<ListedSession>> {
        let inner = self.lock();
        let mut list: Vec<ListedSession> = inner
            .sessions
            .iter()
            .filter(|s| s.opened_at >= from && s.opened_at <= to)
            .map(|s| ListedSession {
                session: s.clone(),
                user_name: inner.names.get(&s.user).cloned(),
            })
            .collect();
        list.sort_by_key(|l| (std::cmp::Reverse(l.session.opened_at), l.session.id));
        list.truncate(usize::try_from(limit).unwrap_or(0));
        ready(Ok(list))
    }
}
