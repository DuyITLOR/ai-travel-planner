//! The model's companion scores, kept per caller: docs/contract/companions.md section 5 step 5.
//! A page load and every server action's revalidation would otherwise each cost a model call.

use std::{collections::HashMap, sync::Mutex, time::Duration};

use tokio::time::Instant;
use uuid::Uuid;

use super::model::{Candidate, Traits};

/// Section 5 step 5.
pub const SCORES_TTL: Duration = Duration::from_secs(10 * 60);
/// One entry per caller; past this, expired entries go first, then the oldest.
pub const SCORES_MAX_ENTRIES: usize = 1000;

/// What the model was asked: the caller's codes and, in order, each candidate's id and codes.
/// Any block, unblock, visibility or travel-profile change alters it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fingerprint {
    me: Traits,
    candidates: Vec<(Uuid, Traits)>,
}

impl Fingerprint {
    fn new(me: &Traits, candidates: &[Candidate]) -> Self {
        Self {
            me: me.clone(),
            candidates: candidates
                .iter()
                .map(|c| (c.user_id, c.traits.clone()))
                .collect(),
        }
    }
}

struct Entry {
    fingerprint: Fingerprint,
    scores: Vec<u8>,
    stored_at: Instant,
}

/// Uses `tokio::time::Instant`, so a test with a paused clock can move past the TTL.
#[derive(Default)]
pub struct ScoreCache {
    entries: Mutex<HashMap<Uuid, Entry>>,
}

impl ScoreCache {
    /// The scores stored for `user` when they were asked about the same `me` and `candidates`
    /// less than `SCORES_TTL` ago.
    pub fn get(&self, user: Uuid, me: &Traits, candidates: &[Candidate]) -> Option<Vec<u8>> {
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let entry = entries.get(&user)?;
        let fresh = entry.stored_at.elapsed() < SCORES_TTL;
        (fresh && entry.fingerprint == Fingerprint::new(me, candidates))
            .then(|| entry.scores.clone())
    }

    /// Stores `scores` for `user`, replacing what was there.
    pub fn put(&self, user: Uuid, me: &Traits, candidates: &[Candidate], scores: Vec<u8>) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if !entries.contains_key(&user) && entries.len() >= SCORES_MAX_ENTRIES {
            entries.retain(|_, e| e.stored_at.elapsed() < SCORES_TTL);
            if entries.len() >= SCORES_MAX_ENTRIES
                && let Some(oldest) = entries
                    .iter()
                    .min_by_key(|(_, e)| e.stored_at)
                    .map(|(id, _)| *id)
            {
                entries.remove(&oldest);
            }
        }
        entries.insert(
            user,
            Entry {
                fingerprint: Fingerprint::new(me, candidates),
                scores,
                stored_at: Instant::now(),
            },
        );
    }

    pub fn len(&self) -> usize {
        self.entries.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(n: u128) -> Candidate {
        Candidate {
            user_id: Uuid::from_u128(n),
            display_name: String::new(),
            bio: None,
            avatar_path: None,
            traits: Traits::default(),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_hit_needs_the_same_candidates_and_a_fresh_entry() {
        let cache = ScoreCache::default();
        let me = Traits::default();
        let user = Uuid::from_u128(1);
        let list = [candidate(2), candidate(3)];
        cache.put(user, &me, &list, vec![40, 60]);
        assert_eq!(cache.get(user, &me, &list), Some(vec![40, 60]));
        assert_eq!(cache.get(user, &me, &list[..1]), None);
        assert_eq!(cache.get(Uuid::from_u128(9), &me, &list), None);
        tokio::time::advance(SCORES_TTL).await;
        assert_eq!(cache.get(user, &me, &list), None);
    }

    #[tokio::test(start_paused = true)]
    async fn the_cache_never_grows_past_its_cap() {
        let cache = ScoreCache::default();
        let me = Traits::default();
        for n in 0..=SCORES_MAX_ENTRIES {
            cache.put(Uuid::from_u128(n as u128), &me, &[], vec![]);
            tokio::time::advance(Duration::from_millis(1)).await;
        }
        assert_eq!(cache.len(), SCORES_MAX_ENTRIES);
        assert_eq!(cache.get(Uuid::from_u128(0), &me, &[]), None);
        assert!(cache.get(Uuid::from_u128(1), &me, &[]).is_some());
    }
}
