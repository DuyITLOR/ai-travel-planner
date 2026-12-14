//! docs/contract/agent.md section 2 step 6a: at most one running turn per conversation. A turn
//! holds its conversation's slot from before the conversation is read (so the plan's budget is
//! read once per turn) until its background task has saved the agent's message, or until the
//! request stops at a later step. The slots live in this api process: a restart loses the
//! running turns (section 4.1) and with them every slot, so no conversation stays blocked.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use uuid::Uuid;

/// The `(user, conversation)` pairs with a turn running.
#[derive(Debug, Default)]
pub struct RunningTurns(Mutex<HashSet<(Uuid, Uuid)>>);

impl RunningTurns {
    /// The slot of `conversation` for `user`, or `None` while a turn of it is running.
    pub fn claim(self: &Arc<Self>, user: Uuid, conversation: Uuid) -> Option<TurnSlot> {
        let key = (user, conversation);
        let mut running = self.0.lock().unwrap_or_else(|e| e.into_inner());
        running.insert(key).then(|| TurnSlot {
            turns: Arc::clone(self),
            key,
        })
    }
}

/// A conversation's slot; dropping it frees the conversation for the next turn.
#[derive(Debug)]
pub struct TurnSlot {
    turns: Arc<RunningTurns>,
    key: (Uuid, Uuid),
}

impl Drop for TurnSlot {
    fn drop(&mut self) {
        let mut running = self.turns.0.lock().unwrap_or_else(|e| e.into_inner());
        running.remove(&self.key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_is_held_until_dropped_and_is_per_user() {
        let turns = Arc::new(RunningTurns::default());
        let (me, other, chat) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let slot = turns.claim(me, chat).expect("free");
        assert!(turns.claim(me, chat).is_none());
        assert!(turns.claim(other, chat).is_some());
        drop(slot);
        assert!(turns.claim(me, chat).is_some());
    }
}
