//! Where PA#2 plans live, for `GET /plans/{planId}` (docs/contract/save-plan.md section 4.8).
//! The save that changed them is retired (section 0): nothing in the api writes a plan any more,
//! so the store only reads; tests seed it with `insert_trip` and `insert_plan`.

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};

use serde_json::Value;
use uuid::Uuid;

use super::model::{Plan, PlanStatus, PlanView, Trip};

/// Why a plan cannot be read.
#[derive(Debug)]
pub enum ReadFailure {
    /// No such plan, or the caller is not in its trip: the same answer for both.
    NotFound,
    /// A draft read by a member who did not create it.
    NotOwner,
    /// Storage broke, or a stored plan is malformed. The message is logged, never sent.
    Internal(String),
}

pub trait PlanStore: Send + Sync {
    /// `GET /plans/{planId}`: the plan as `user` may see it now.
    fn read(&self, user: Uuid, plan_id: Uuid) -> Result<Value, ReadFailure>;
}

#[derive(Default)]
struct State {
    trips: HashMap<Uuid, Trip>,
    plans: HashMap<Uuid, Plan>,
}

/// In-memory store, the only one: PA#2 plans never reached Postgres.
#[derive(Default)]
pub struct InMemoryPlanStore {
    state: Mutex<State>,
}

impl InMemoryPlanStore {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds a trip, or changes one (members, budget, caps). A change is an edit of each of
    /// the trip's plans (contract section 3): version + 1, back to draft.
    pub fn insert_trip(&self, trip: Trip) {
        let mut state = self.lock();
        let id = trip.id;
        if state.trips.insert(id, trip).is_some() {
            reopen_plans(&mut state, id);
        }
    }

    pub fn insert_plan(&self, plan: Plan) {
        self.lock().plans.insert(plan.id, plan);
    }

    /// A member leaves the trip (or is removed from it).
    pub fn remove_member(&self, trip: Uuid, user: Uuid) {
        let mut state = self.lock();
        if let Some(t) = state.trips.get_mut(&trip) {
            t.members.retain(|m| m.user_id != user);
            reopen_plans(&mut state, trip);
        }
    }

    pub fn plan(&self, id: Uuid) -> Option<Plan> {
        self.lock().plans.get(&id).cloned()
    }
}

/// Every plan of a changed trip becomes a new draft version.
fn reopen_plans(state: &mut State, trip: Uuid) {
    for plan in state.plans.values_mut().filter(|p| p.trip_id == trip) {
        plan.version += 1;
        plan.status = PlanStatus::Draft;
        plan.saved_at = None;
        plan.saved_by = None;
    }
}

impl PlanStore for InMemoryPlanStore {
    fn read(&self, user: Uuid, plan_id: Uuid) -> Result<Value, ReadFailure> {
        let state = self.lock();
        let plan = state.plans.get(&plan_id).ok_or(ReadFailure::NotFound)?;
        let trip = state
            .trips
            .get(&plan.trip_id)
            .ok_or(ReadFailure::NotFound)?;
        if !trip.is_member(user) {
            return Err(ReadFailure::NotFound);
        }
        // A draft is the creator's own until it is saved.
        if plan.status == PlanStatus::Draft && plan.created_by != user {
            return Err(ReadFailure::NotOwner);
        }
        if !plan.is_well_formed() {
            return Err(ReadFailure::Internal(format!(
                "stored plan {plan_id} is malformed"
            )));
        }
        serde_json::to_value(PlanView::new(plan, trip))
            .map_err(|e| ReadFailure::Internal(e.to_string()))
    }
}
