//! The greedy scheduler of the brief's fallback (section 5): the model only orders the places,
//! code places the times. Each day starts at the starting point at `hours.from`; a place is taken
//! when its travel, opening period, rain and price all fit, preferring an early start and a high
//! rank. Everyone buys the cheapest item of each stop, so the cost per member is the same.
//! When few places fit the hours (an evening window over five days), the first days would take
//! them all and leave a date empty: the trip is then planned again with fewer stops a day.

use std::collections::HashSet;

use super::{
    data::Dataset,
    request::{ItemChoice, Request, Stop, date_str, hhmm},
    rules::RAIN_ABOVE,
    tools::{Found, RainByDate},
};

/// The shortest stop worth making, and the longest the scheduler plans.
const MIN_STAY: u32 = 30;
const MAX_STAY: u32 = 150;
const MAX_STOPS_PER_DAY: usize = 6;
/// Start times are rounded up to this many minutes.
const STEP: u32 = 5;
/// Minutes of waiting worth one place of rank.
const RANK_WEIGHT: u32 = 12;

struct Slot {
    start: u32,
    end: u32,
}

/// Where `place` fits after being at `cur` until `t`, or `None`.
fn fit(
    data: &Dataset,
    req: &Request,
    f: &Found,
    date: chrono::NaiveDate,
    cur: &str,
    t: u32,
    rain: Option<&Vec<Option<u8>>>,
) -> Option<Slot> {
    let place = data.place(&f.id)?;
    let arrive = t.checked_add(data.travel(cur, &f.id)?)?;
    let stay = u32::try_from(place.typical_duration_min)
        .unwrap_or(60)
        .clamp(MIN_STAY, MAX_STAY);
    let wet = |a: u32, b: u32| {
        f.setting == "outdoor"
            && req.in_forecast(date)
            && rain.is_some_and(|r| {
                (a / 60..b.div_ceil(60)).any(|h| {
                    r.get(h as usize)
                        .copied()
                        .flatten()
                        .is_some_and(|p| p > RAIN_ABOVE)
                })
            })
    };
    for (open, close) in data.open_periods(place, date) {
        let start = arrive.max(open).max(req.from).div_ceil(STEP) * STEP;
        let limit = close.min(req.to);
        if start + MIN_STAY > limit {
            continue;
        }
        let end = (start + stay).min(limit);
        if !wet(start, end) {
            return Some(Slot { start, end });
        }
    }
    None
}

/// One day of at most `max_stops` stops, spending at most `allowance` per member.
#[allow(clippy::too_many_arguments)]
fn plan_day(
    data: &Dataset,
    req: &Request,
    date: chrono::NaiveDate,
    ranked: &[Found],
    used: &mut HashSet<String>,
    allowance: i64,
    rain: Option<&Vec<Option<u8>>>,
    max_stops: usize,
) -> (Vec<Stop>, i64) {
    let day = date_str(date);
    let (mut cur, mut t, mut spent) = (req.starting_point.clone(), req.from, 0i64);
    let mut stops = Vec::new();
    while stops.len() < max_stops && t + MIN_STAY <= req.to {
        let best = ranked
            .iter()
            .enumerate()
            .filter(|(_, f)| !used.contains(&f.id) && spent + f.cheapest_vnd <= allowance)
            .filter_map(|(rank, f)| {
                let slot = fit(data, req, f, date, &cur, t, rain)?;
                let score = (slot.start - t)
                    + RANK_WEIGHT * u32::try_from(rank).unwrap_or(u32::MAX / 2).min(1000);
                Some((score, f, slot))
            })
            .min_by_key(|(score, _, _)| *score);
        let Some((_, f, slot)) = best else { break };
        let Some(item) = data.menu(&f.id).first() else {
            break;
        };
        spent += item.price_vnd;
        used.insert(f.id.clone());
        stops.push(Stop {
            date: day.clone(),
            place: f.id.clone(),
            start: hhmm(slot.start),
            end: hhmm(slot.end),
            items: vec![ItemChoice {
                item: item.item_id.clone(),
            }],
        });
        cur.clone_from(&f.id);
        t = slot.end;
    }
    (stops, spent)
}

/// The whole trip. `ranked` is the candidates in the order the model (or the fallback) chose;
/// `rain` the weather calls' answers. Every date needs a stop (eval rule EMPTY_DAY): when the
/// greedy plan leaves one empty, the trip is planned again with one stop a day fewer, down to one,
/// and the first plan with a stop on every date is kept. A plan with no empty date is unchanged.
pub fn schedule(data: &Dataset, req: &Request, ranked: &[Found], rain: &RainByDate) -> Vec<Stop> {
    let mut best: Option<(usize, Vec<Stop>)> = None;
    for max_stops in (1..=MAX_STOPS_PER_DAY).rev() {
        let stops = schedule_with(data, req, ranked, rain, max_stops);
        let covered = req
            .dates
            .iter()
            .filter(|&&d| {
                let day = date_str(d);
                stops.iter().any(|s| s.date == day)
            })
            .count();
        if covered == req.dates.len() {
            return stops;
        }
        if best.as_ref().is_none_or(|(c, _)| covered > *c) {
            best = Some((covered, stops));
        }
    }
    best.map(|(_, stops)| stops).unwrap_or_default()
}

fn schedule_with(
    data: &Dataset,
    req: &Request,
    ranked: &[Found],
    rain: &RainByDate,
    max_stops: usize,
) -> Vec<Stop> {
    let limit = req.per_member_limit();
    let mut used = HashSet::new();
    let mut spent = 0i64;
    let mut out = Vec::new();
    let n = req.dates.len();
    for (i, &date) in req.dates.iter().enumerate() {
        let days_left = i64::try_from(n - i).unwrap_or(1);
        let left = (limit - spent).max(0);
        let day_rain = rain.get(&date_str(date));
        let (mut stops, mut cost) = plan_day(
            data,
            req,
            date,
            ranked,
            &mut used,
            left / days_left,
            day_rain,
            max_stops,
        );
        if stops.is_empty() {
            // Nothing fit this day's share: take the cheapest places with all that is left.
            let mut cheap = ranked.to_vec();
            cheap.sort_by_key(|f| f.cheapest_vnd);
            (stops, cost) = plan_day(
                data, req, date, &cheap, &mut used, left, day_rain, max_stops,
            );
        }
        spent += cost;
        out.extend(stops);
    }
    out
}

/// The fallback order when the model is not used or does not answer: most shared interests
/// first, then the order of the data.
pub fn rank_by_interests(found: &[Found], interests: &[String]) -> Vec<Found> {
    let mut out = found.to_vec();
    out.sort_by_key(|f| {
        std::cmp::Reverse(f.interests.iter().filter(|c| interests.contains(c)).count())
    });
    out
}

/// Puts the ids the model chose first, in its order, then every other candidate by interests.
pub fn apply_order(found: &[Found], order: &[String], interests: &[String]) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for id in order {
        if let Some(f) = found.iter().find(|f| &f.id == id)
            && !out.iter().any(|o| o.id == f.id)
        {
            out.push(f.clone());
        }
    }
    let rest: Vec<Found> = found
        .iter()
        .filter(|f| !out.iter().any(|o| o.id == f.id))
        .cloned()
        .collect();
    out.extend(rank_by_interests(&rest, interests));
    out
}
