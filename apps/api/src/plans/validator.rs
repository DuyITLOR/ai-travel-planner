//! Money in integer VND: the bound every amount the api reports is clamped to, and the costs of
//! a PA#2 plan shown by `GET /plans/{planId}`. The PA#2 rules `over-member-cap` and
//! `over-trip-budget` went with the retired save (docs/contract/save-plan.md section 0); the
//! rules that run now are the agent's (`agent::validator`, docs/contract/agent.md section 4.5).

use super::model::{Plan, Stop, Trip};

/// 2^53 - 1: the largest amount the contract sends. Anything larger is reported as this.
pub const MAX_VND: i64 = 9_007_199_254_740_991;

/// Every amount the api reports, stored or computed, is clamped to 0 ..= 2^53 - 1.
pub fn clamp(v: i64) -> i64 {
    v.clamp(0, MAX_VND)
}

/// Cost of one stop for one person.
pub fn stop_cost(stop: &Stop) -> i64 {
    clamp(stop.items.iter().fold(0i64, |acc, i| {
        acc.saturating_add(clamp(i.unit_price_vnd).saturating_mul(i.quantity.max(0)))
    }))
}

/// Everyone in the trip follows the same schedule, so each person spends this much.
pub fn per_person_cost(plan: &Plan) -> i64 {
    clamp(
        plan.stops
            .iter()
            .fold(0i64, |acc, s| acc.saturating_add(stop_cost(s))),
    )
}

/// What the whole trip spends.
pub fn total_cost(plan: &Plan, trip: &Trip) -> i64 {
    clamp(per_person_cost(plan).saturating_mul(trip.members.len() as i64))
}
