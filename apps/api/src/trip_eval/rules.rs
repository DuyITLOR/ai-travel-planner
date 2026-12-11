//! The validator behind `compute_cost` and `validate_plan`: the rules of eval/README.md
//! (*The rules*, *Spending*), worked out again from the data, never from what a plan says.

use std::collections::BTreeMap;

use serde::Serialize;

use super::{
    data::Dataset,
    request::{Budget, Request, Stop, date_str, minutes},
};
use crate::agent::model::parse_day;

/// A chance of rain above this, in percent, refuses an outdoor stop. Exactly 60 is allowed.
pub const RAIN_ABOVE: u8 = 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Violation {
    /// 1-based, as the stop is listed in the plan; `None` for the whole plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop: Option<usize>,
    pub rule: &'static str,
    pub message: String,
}

fn v(stop: Option<usize>, rule: &'static str, message: String) -> Violation {
    Violation {
        stop,
        rule,
        message,
    }
}

/// What each member spends: every item of a stop, once per member (`qty` 1, `for` everyone).
/// A stop at an unknown place or with an unknown item adds nothing; `check` reports it.
pub fn cost(stops: &[Stop], req: &Request, data: &Dataset) -> BTreeMap<String, i64> {
    let mut each: i64 = 0;
    for s in stops {
        for e in &s.items {
            if let Some(item) = data.item(&e.item).filter(|i| i.place_id == s.place) {
                each = each.saturating_add(item.price_vnd);
            }
        }
    }
    req.members.iter().map(|m| (m.clone(), each)).collect()
}

/// Every rule a plan breaks, in the order the eval checks them.
pub fn check(stops: &[Stop], req: &Request, data: &Dataset) -> Vec<Violation> {
    let mut out = Vec::new();
    // Stops in time order, keeping the number they have in the plan.
    let mut timed: Vec<(usize, &Stop, u32, u32)> = Vec::new();
    for (i, s) in stops.iter().enumerate() {
        let n = i + 1;
        match (parse_day(&s.date), minutes(&s.start), minutes(&s.end)) {
            (Some(_), Some(a), Some(b)) if a < b => timed.push((n, s, a, b)),
            _ => out.push(v(Some(n), "SCHEMA", format!("bad date or times {s:?}"))),
        }
    }
    if !out.is_empty() {
        return out;
    }
    timed.sort_by(|x, y| {
        x.1.date
            .cmp(&y.1.date)
            .then(x.2.cmp(&y.2))
            .then(x.0.cmp(&y.0))
    });

    let dates: Vec<String> = req.dates.iter().map(|d| date_str(*d)).collect();
    for &(n, s, a, b) in &timed {
        let at = Some(n);
        if !dates.contains(&s.date) {
            out.push(v(
                at,
                "OUTSIDE_REQUEST",
                format!("{} is not a requested date", s.date),
            ));
        } else if a < req.from || b > req.to {
            out.push(v(
                at,
                "OUTSIDE_REQUEST",
                "outside the requested hours".into(),
            ));
        }
        let Some(place) = data.place(&s.place) else {
            out.push(v(at, "PLACE_NOT_FOUND", format!("no place {}", s.place)));
            continue;
        };
        let candidate = data.is_candidate(place);
        if !candidate {
            out.push(v(
                at,
                "PLACE_NOT_CANDIDATE",
                format!("{} cannot be a candidate", s.place),
            ));
        }
        if let Some(date) = parse_day(&s.date) {
            let open = data.open_periods(place, date);
            if place.has_hours() && !open.iter().any(|&(o, c)| o <= a && b <= c) {
                out.push(v(
                    at,
                    "CLOSED",
                    format!("{} is not open {}-{}", s.place, s.start, s.end),
                ));
            }
            if place.indoor_outdoor == "outdoor"
                && req.in_forecast(date)
                && let Some(rain) = data.rain(&s.date)
            {
                let wet = (a / 60..b.div_ceil(60)).any(|h| {
                    rain.get(h as usize)
                        .copied()
                        .flatten()
                        .is_some_and(|p| p > RAIN_ABOVE)
                });
                if wet {
                    out.push(v(
                        at,
                        "RAIN",
                        format!("{} is outdoor and it may rain", s.place),
                    ));
                }
            }
        }
        for e in &s.items {
            if data.item(&e.item).is_none_or(|i| i.place_id != s.place) {
                out.push(v(
                    at,
                    "ITEM_NOT_FOUND",
                    format!("{} is not on the menu of {}", e.item, s.place),
                ));
            }
        }
        if candidate && s.items.is_empty() {
            out.push(v(at, "NO_ITEM", "every member chooses nothing here".into()));
        }
    }

    // Travel: each day starts from the starting point at hours.from.
    for date in &dates {
        let mut prev = (req.starting_point.as_str(), req.from);
        let mut first = true;
        for &(n, s, a, b) in timed.iter().filter(|t| &t.1.date == date) {
            if !(first && a < req.from) {
                let gap = i64::from(a) - i64::from(prev.1);
                match data.travel(prev.0, &s.place) {
                    None => out.push(v(
                        Some(n),
                        "TRAVEL_TIME",
                        format!("no route {} → {}", prev.0, s.place),
                    )),
                    Some(_) if gap < 0 => {
                        out.push(v(Some(n), "TRAVEL_TIME", "overlaps the stop before".into()))
                    }
                    Some(need) if i64::from(need) > gap => out.push(v(
                        Some(n),
                        "TRAVEL_TIME",
                        format!("{need} min from {} but the gap is {gap} min", prev.0),
                    )),
                    Some(_) => {}
                }
            }
            prev = (s.place.as_str(), b);
            first = false;
        }
        if !timed.iter().any(|t| &t.1.date == date) {
            out.push(v(None, "EMPTY_DAY", format!("no stop on {date}")));
        }
    }

    let spent = cost(stops, req, data);
    match &req.budget {
        Budget::Individual { amount } => {
            if spent.values().any(|&c| c > *amount) {
                out.push(v(None, "OVER_AMOUNT", format!("over the amount {amount}")));
            }
        }
        Budget::Group { total, caps } => {
            if let Some(lowest) = caps.iter().flatten().min()
                && spent.values().any(|c| c > lowest)
            {
                out.push(v(
                    None,
                    "OVER_CAP",
                    format!("a member spends over the lowest cap {lowest}"),
                ));
            }
            let sum = spent.values().fold(0i64, |a, c| a.saturating_add(*c));
            if sum > *total {
                out.push(v(
                    None,
                    "OVER_TOTAL",
                    format!("the group spends {sum}, over {total}"),
                ));
            }
        }
    }
    out
}
