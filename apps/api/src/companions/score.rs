//! The rule score of docs/contract/companions.md section 5: pure, no I/O. It is the answer when
//! the model is missing or fails, and the order that picks which candidates the model sees.

use super::model::{Reason, Traits};
use crate::travel_profile::model::{DailyBudget, Pace};

const INTERESTS_MAX: usize = 60;
const STEP_SAME: u8 = 15;
const STEP_ADJACENT: u8 = 7;
const FREE_TIMES_POINTS: u8 = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleScore {
    /// 0 to 100.
    pub score: u8,
    pub shared_interests: Vec<&'static str>,
    pub reasons: Vec<Reason>,
}

/// 60 × shared / union, rounded half up with integer arithmetic; 0 when neither has a tag.
fn interest_points(shared: usize, union: usize) -> u8 {
    if union == 0 {
        return 0;
    }
    let points = INTERESTS_MAX
        .saturating_mul(shared)
        .saturating_mul(2)
        .saturating_add(union)
        / union.saturating_mul(2);
    u8::try_from(points.min(INTERESTS_MAX)).unwrap_or(0)
}

/// Same code 15, neighbours in `order` 7, otherwise (or either unset) 0.
fn step_points<T: PartialEq>(order: &[T], a: Option<&T>, b: Option<&T>) -> u8 {
    let (Some(a), Some(b)) = (a, b) else {
        return 0;
    };
    let pos = |x: &T| order.iter().position(|o| o == x);
    match (pos(a), pos(b)) {
        (Some(i), Some(j)) if i == j => STEP_SAME,
        (Some(i), Some(j)) if i.abs_diff(j) == 1 => STEP_ADJACENT,
        _ => 0,
    }
}

/// How well `other` fits `me`, with the codes behind it.
pub fn rule_score(me: &Traits, other: &Traits) -> RuleScore {
    let shared_interests: Vec<&'static str> = me
        .interests
        .iter()
        .copied()
        .filter(|tag| other.interests.contains(tag))
        .collect();
    let union = me.interests.len() + other.interests.len() - shared_interests.len();
    let interests = interest_points(shared_interests.len(), union);
    let pace = step_points(Pace::ALL, me.pace.as_ref(), other.pace.as_ref());
    let budget = step_points(
        DailyBudget::ALL,
        me.daily_budget.as_ref(),
        other.daily_budget.as_ref(),
    );
    let shares_free_time = me.free_times.iter().any(|f| other.free_times.contains(f));
    let free_times = if shares_free_time {
        FREE_TIMES_POINTS
    } else {
        0
    };

    let mut reasons = Vec::new();
    if !shared_interests.is_empty() {
        reasons.push(Reason::Interests);
    }
    if pace == STEP_SAME {
        reasons.push(Reason::Pace);
    }
    if budget == STEP_SAME {
        reasons.push(Reason::Budget);
    }
    if shares_free_time {
        reasons.push(Reason::FreeTimes);
    }
    RuleScore {
        score: interests
            .saturating_add(pace)
            .saturating_add(budget)
            .saturating_add(free_times),
        shared_interests,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::travel_profile::model::FreeTime;

    fn traits(
        interests: &[&'static str],
        pace: Option<Pace>,
        budget: Option<DailyBudget>,
        free: &[FreeTime],
    ) -> Traits {
        Traits {
            interests: interests.to_vec(),
            pace,
            daily_budget: budget,
            free_times: free.to_vec(),
        }
    }

    #[test]
    fn identical_profiles_score_100_with_every_reason() {
        let t = traits(
            &["culture", "cafe"],
            Some(Pace::Moderate),
            Some(DailyBudget::From300kTo500k),
            &[FreeTime::Sunday],
        );
        let s = rule_score(&t, &t);
        assert_eq!(s.score, 100);
        assert_eq!(s.shared_interests, vec!["culture", "cafe"]);
        assert_eq!(
            s.reasons,
            vec![
                Reason::Interests,
                Reason::Pace,
                Reason::Budget,
                Reason::FreeTimes
            ]
        );
    }

    #[test]
    fn empty_profiles_score_0_without_reasons() {
        let s = rule_score(&Traits::default(), &Traits::default());
        assert_eq!(s.score, 0);
        assert!(s.reasons.is_empty());
    }

    #[test]
    fn interests_are_jaccard_of_60_rounded_half_up() {
        assert_eq!(interest_points(1, 3), 20);
        assert_eq!(interest_points(1, 8), 8); // 7.5 rounds up
        assert_eq!(interest_points(2, 7), 17); // 17.14
        assert_eq!(interest_points(0, 4), 0);
        assert_eq!(interest_points(0, 0), 0);
    }

    #[test]
    fn neighbouring_pace_and_budget_give_7_without_a_reason() {
        let a = traits(&[], Some(Pace::Relaxed), Some(DailyBudget::Under300k), &[]);
        let b = traits(
            &[],
            Some(Pace::Moderate),
            Some(DailyBudget::From300kTo500k),
            &[],
        );
        let s = rule_score(&a, &b);
        assert_eq!(s.score, 14);
        assert!(s.reasons.is_empty());
        let far = traits(&[], Some(Pace::Packed), Some(DailyBudget::Over1m), &[]);
        assert_eq!(rule_score(&a, &far).score, 0);
        let unset = traits(&[], None, None, &[]);
        assert_eq!(rule_score(&a, &unset).score, 0);
    }
}
