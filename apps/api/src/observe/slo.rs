//! The SLO of docs/contract/agent.md section 4.11, as a pure function over the durations of the
//! turns in its window.

use super::Slo;

/// Where the turns of one window stand against the SLO.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SloStatus {
    pub turns_in_window: u64,
    /// The share of turns within `turn_seconds`, in percent, cut to one decimal; `None` when the
    /// window has fewer than `min_turns` turns (not judged).
    pub within_percent: Option<f64>,
    /// Judged and under `target_percent`.
    pub breached: bool,
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Section 4.11: the turns of the window (`elapsed_ms` each) against `slo`. The breach is decided
/// on integers, so exactly the target is never a breach.
pub fn evaluate(elapsed_ms: &[u64], slo: &Slo) -> SloStatus {
    let total = count(elapsed_ms.len());
    if total < u64::from(slo.min_turns) || total == 0 {
        return SloStatus {
            turns_in_window: total,
            within_percent: None,
            breached: false,
        };
    }
    let limit_ms = u64::from(slo.turn_seconds).saturating_mul(1000);
    let within = count(elapsed_ms.iter().filter(|ms| **ms <= limit_ms).count());
    let per_mille = within.saturating_mul(1000) / total;
    let breached = u128::from(within) * 100 < u128::from(slo.target_percent) * u128::from(total);
    SloStatus {
        turns_in_window: total,
        within_percent: Some(f64::from(u32::try_from(per_mille).unwrap_or(1000)) / 10.0),
        breached,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slo() -> Slo {
        Slo::default()
    }

    #[test]
    fn fewer_turns_than_the_minimum_are_not_judged() {
        let status = evaluate(&[90_000; 4], &slo());
        assert_eq!(status.turns_in_window, 4);
        assert_eq!(status.within_percent, None);
        assert!(!status.breached);
        assert_eq!(evaluate(&[], &slo()).within_percent, None);
    }

    #[test]
    fn exactly_the_target_is_not_a_breach() {
        let mut turns = vec![1_000; 9];
        turns.push(60_001);
        let status = evaluate(&turns, &slo());
        assert_eq!(status.within_percent, Some(90.0));
        assert!(!status.breached);
    }

    #[test]
    fn under_the_target_is_a_breach() {
        let status = evaluate(&[1_000, 1_000, 1_000, 61_000, 70_000], &slo());
        assert_eq!(status.within_percent, Some(60.0));
        assert!(status.breached);
    }

    #[test]
    fn sixty_seconds_is_within_and_the_percent_is_cut_not_rounded() {
        let status = evaluate(&[60_000, 60_000, 60_000, 60_000, 60_000], &slo());
        assert_eq!(status.within_percent, Some(100.0));
        let status = evaluate(
            &[1, 1, 61_000],
            &Slo {
                min_turns: 3,
                ..slo()
            },
        );
        assert_eq!(status.within_percent, Some(66.6));
        assert!(status.breached);
    }
}
