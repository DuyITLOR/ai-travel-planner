//! The schedule rules of docs/contract/agent.md section 4.5, and the costs of section 3.
//! Pure code: the same check answers the `validate_plan` tool and runs a last time on the
//! schedule the server returns. Names, prices and every amount come from `PlaceData`; the
//! model only supplies ids, times and quantities. Amounts use saturating arithmetic and are
//! clamped to 0 ..= 2^53 - 1 with `plans::validator::clamp`.

use std::collections::HashSet;

use super::model::{
    CostView, ItemView, PlaceData, QUANTITY_MAX, StopView, TripRequest, Violation, format_hhmm,
    is_place_id, vnd,
};
use crate::plans::validator::clamp;

const DAY_MINUTES: u32 = 24 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftItem {
    pub item_id: String,
    pub quantity: i64,
}

/// One stop as the model proposed it: ids, times in minutes since midnight, quantities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftStop {
    pub place_id: String,
    pub start: u32,
    pub end: u32,
    pub items: Vec<DraftItem>,
}

/// A draft after the server filled names and prices and ran the rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub stops: Vec<StopView>,
    pub cost: CostView,
    pub violations: Vec<Violation>,
    /// Section 3 RuleWarning: what the rules could not check (`rain-unchecked`). Never blocks
    /// and never counts towards `complete`; the same shape as a Violation.
    pub warnings: Vec<Violation>,
    /// Section 4.5 "Ngày đi hợp lý": what makes the day a poor one though it passes the rules.
    /// Filled by the schedule turn (`ScheduleContext::check`), empty elsewhere; never blocks.
    pub advice: Vec<Violation>,
}

impl Checked {
    pub fn rule_codes(&self) -> Vec<&'static str> {
        self.violations.iter().map(|v| v.rule).collect()
    }
}

fn violation(rule: &'static str, message: String, place_id: Option<&str>) -> Violation {
    Violation {
        rule,
        message,
        place_id: place_id.map(str::to_string),
        amount_vnd: None,
        limit_vnd: None,
    }
}

/// One line per item of a stop: a repeated `itemId` is folded into its first line with the
/// quantities summed and capped at `QUANTITY_MAX` (section 3 `items[].quantity`), so the
/// client never gets two lines with the same id.
pub fn merge_items(items: Vec<DraftItem>) -> Vec<DraftItem> {
    let mut out: Vec<DraftItem> = Vec::with_capacity(items.len());
    for item in items {
        match out.iter_mut().find(|i| i.item_id == item.item_id) {
            Some(seen) => {
                seen.quantity = seen
                    .quantity
                    .saturating_add(item.quantity)
                    .min(QUANTITY_MAX);
            }
            None => out.push(item),
        }
    }
    out
}

/// At most `max` characters of text the model wrote, for a message.
fn short(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Whether `start`..`end` of `day` lies inside one opening range of that day, or inside a
/// range of the day before that runs past midnight (`["17:00","26:00"]` covers 00:00–02:00).
pub fn within_opening_hours(
    today: &[(u32, u32)],
    yesterday: &[(u32, u32)],
    start: u32,
    end: u32,
) -> bool {
    let inside = |(open, close): (u32, u32)| open <= start && end <= close;
    today.iter().copied().any(inside)
        || yesterday
            .iter()
            .filter(|(_, close)| *close > DAY_MINUTES)
            .any(|&(open, close)| {
                open.saturating_sub(DAY_MINUTES) <= start && end <= close - DAY_MINUTES
            })
}

/// Cost of one stop for one person.
pub fn stop_cost(items: &[ItemView]) -> i64 {
    clamp(items.iter().fold(0i64, |acc, i| {
        acc.saturating_add(clamp(i.unit_price_vnd).saturating_mul(i.quantity.max(0)))
    }))
}

/// Section 3 `cost`: the sum of the stops, times the number of people.
pub fn cost(stops: &[StopView], request: &TripRequest) -> CostView {
    let per_person = clamp(stops.iter().fold(0i64, |acc, s| {
        acc.saturating_add(clamp(s.cost_per_person_vnd))
    }));
    CostView {
        per_person_vnd: per_person,
        people: request.people,
        total_vnd: clamp(per_person.saturating_mul(request.people.max(0))),
        budget_per_person_vnd: clamp(request.per_person_limit()),
        group_budget_vnd: request.group_budget_vnd.map(clamp),
    }
}

/// Rain probability of each hour 00..23 of the trip day, for `rain-outdoor`. The caller hands
/// it over only for a day inside the 7-day forecast (section 4.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rain {
    pub by_hour: [u8; 24],
}

/// `rain-outdoor` fires above this probability.
pub const RAIN_LIMIT_PERCENT: u8 = 60;

impl Rain {
    /// The first hour touched by `start`..`end` (minutes) with rain above the limit.
    fn wet_hour(&self, start: u32, end: u32) -> Option<(u32, u8)> {
        let last = end.saturating_sub(1).max(start) / 60;
        (start / 60..=last)
            .filter_map(|h| {
                let p = *self.by_hour.get(usize::try_from(h).ok()?)?;
                (p > RAIN_LIMIT_PERCENT).then_some((h, p))
            })
            .next()
    }
}

/// Section 4.5 without a forecast: `rain-outdoor` cannot run, so every outdoor stop comes back
/// as a `rain-unchecked` warning instead.
pub fn check(
    request: &TripRequest,
    draft: &[DraftStop],
    allowed: &HashSet<String>,
    data: &PlaceData,
) -> Checked {
    check_with(request, draft, allowed, data, None)
}

/// Section 4.5. `allowed` is the request's `placeIds`. Stops come back in time order; places
/// and items the data does not have are dropped and reported. `rain` is `None` when the day has
/// no forecast: an outdoor stop is then a `rain-unchecked` warning, not a violation.
pub fn check_with(
    request: &TripRequest,
    draft: &[DraftStop],
    allowed: &HashSet<String>,
    data: &PlaceData,
    rain: Option<&Rain>,
) -> Checked {
    let (trip_start, trip_end) = request.window();
    let (today, yesterday) = request.weekday_keys().unwrap_or(("", ""));

    let mut ordered: Vec<&DraftStop> = draft.iter().collect();
    ordered.sort_by_key(|s| (s.start, s.end));

    let mut violations = Vec::new();
    let mut warnings = Vec::new();
    let mut stops: Vec<StopView> = Vec::new();
    // Previous kept stop: place id and end, for the travel time.
    let mut previous: Option<(String, u32)> = None;
    // Latest end of every kept stop so far: a long stop can contain several later ones.
    let mut latest_end: Option<u32> = None;

    for d in ordered {
        let place = data
            .places
            .get(&d.place_id)
            .filter(|_| allowed.contains(&d.place_id));
        let Some(place) = place else {
            let shown = is_place_id(&d.place_id).then_some(d.place_id.as_str());
            violations.push(violation(
                "unknown-place",
                format!(
                    "Điểm \"{}\" không nằm trong các điểm bạn đã chọn nên đã bị bỏ khỏi lịch.",
                    short(&d.place_id, 20)
                ),
                shown,
            ));
            continue;
        };
        let pid = Some(place.id.as_str());

        let mut items = Vec::new();
        for i in &d.items {
            match data.item(&place.id, &i.item_id) {
                Some(m) => items.push(ItemView {
                    item_id: m.item_id.clone(),
                    name: m.name.clone(),
                    unit_price_vnd: clamp(m.price_vnd),
                    quantity: i.quantity,
                }),
                None => violations.push(violation(
                    "unknown-item",
                    format!(
                        "Món \"{}\" không có trong thực đơn của {} nên đã bị bỏ.",
                        short(&i.item_id, 40),
                        place.name
                    ),
                    pid,
                )),
            }
        }

        if d.start < trip_start || d.end > trip_end || d.end <= d.start {
            violations.push(violation(
                "outside-trip-window",
                format!(
                    "{} xếp {}–{}, ngoài khung giờ chuyến đi {}–{}.",
                    place.name,
                    format_hhmm(d.start),
                    format_hhmm(d.end),
                    request.start,
                    request.end
                ),
                pid,
            ));
        }

        let overlaps = latest_end.is_some_and(|busy_until| d.start < busy_until);
        if let Some(busy_until) = latest_end
            && overlaps
        {
            violations.push(violation(
                "overlap",
                format!(
                    "{} bắt đầu lúc {}, trước khi điểm trước kết thúc lúc {}.",
                    place.name,
                    format_hhmm(d.start),
                    format_hhmm(busy_until)
                ),
                pid,
            ));
        }

        if !within_opening_hours(
            &place.ranges(today),
            &place.ranges(yesterday),
            d.start,
            d.end,
        ) {
            violations.push(violation(
                "outside-opening-hours",
                format!(
                    "{} không mở cửa suốt {}–{} ngày {}.",
                    place.name,
                    format_hhmm(d.start),
                    format_hhmm(d.end),
                    request.day
                ),
                pid,
            ));
        }

        let travel = previous
            .as_ref()
            .and_then(|(prev_id, _)| data.minutes(prev_id, &place.id));
        // No known route from the stop before: the ride cannot be checked, so the gap is not
        // shown to be enough (section 4.5). An overlapping stop has no gap to ride in and is
        // already `overlap`.
        if let (Some((prev_id, _)), None) = (&previous, travel)
            && !overlaps
        {
            let prev_name = data
                .places
                .get(prev_id)
                .map_or(prev_id.as_str(), |p| p.name.as_str());
            violations.push(violation(
                "travel-too-long",
                format!(
                    "Không có thời gian đi xe máy từ {} tới {} trong dữ liệu, nên không kiểm được khoảng trống giữa hai điểm.",
                    prev_name, place.name
                ),
                pid,
            ));
        }
        if let (Some((_, prev_end)), Some(minutes)) = (&previous, travel) {
            let gap = i64::from(d.start) - i64::from(*prev_end);
            if gap < minutes {
                violations.push(violation(
                    "travel-too-long",
                    format!(
                        "Từ điểm trước tới {} mất {} phút xe máy, nhưng lịch chỉ chừa {} phút.",
                        place.name,
                        minutes,
                        gap.max(0)
                    ),
                    pid,
                ));
            }
        }

        if place.indoor_outdoor == "outdoor" && d.end > d.start {
            match rain {
                Some(r) => {
                    if let Some((hour, percent)) = r.wet_hour(d.start, d.end) {
                        violations.push(violation(
                            "rain-outdoor",
                            format!(
                                "{} ở ngoài trời, mà lúc {} khả năng mưa là {}% (trên {}%).",
                                place.name,
                                format_hhmm(hour * 60),
                                percent,
                                RAIN_LIMIT_PERCENT
                            ),
                            pid,
                        ));
                    }
                }
                // No forecast for the day: say so rather than pass the stop silently.
                None => warnings.push(violation(
                    "rain-unchecked",
                    format!(
                        "Chưa có dự báo thời tiết cho ngày {}: chưa kiểm tra mưa ở {} (điểm ngoài trời).",
                        request.day, place.name
                    ),
                    pid,
                )),
            }
        }

        let cost_per_person_vnd = stop_cost(&items);
        stops.push(StopView {
            place_id: place.id.clone(),
            name: place.name.clone(),
            start: format_hhmm(d.start),
            end: format_hhmm(d.end),
            travel_minutes_from_previous: travel,
            items,
            cost_per_person_vnd,
        });
        previous = Some((place.id.clone(), d.end));
        latest_end = Some(latest_end.map_or(d.end, |e| e.max(d.end)));
    }

    let cost = cost(&stops, request);
    if cost.per_person_vnd > cost.budget_per_person_vnd {
        violations.push(Violation {
            rule: "over-budget",
            message: if cost.budget_per_person_vnd < request.budget_per_person_vnd {
                format!(
                    "Mỗi người chi {}, vượt mức trần thấp nhất trong nhóm là {}.",
                    vnd(cost.per_person_vnd),
                    vnd(cost.budget_per_person_vnd)
                )
            } else {
                format!(
                    "Mỗi người chi {}, vượt mức {}.",
                    vnd(cost.per_person_vnd),
                    vnd(cost.budget_per_person_vnd)
                )
            },
            place_id: None,
            amount_vnd: Some(cost.per_person_vnd),
            limit_vnd: Some(cost.budget_per_person_vnd),
        });
    }
    if let Some(group) = cost.group_budget_vnd
        && cost.total_vnd > group
    {
        violations.push(Violation {
            rule: "over-group-budget",
            message: format!(
                "Cả nhóm {} người chi {}, vượt tổng của nhóm là {}.",
                cost.people,
                vnd(cost.total_vnd),
                vnd(group)
            ),
            place_id: None,
            amount_vnd: Some(cost.total_vnd),
            limit_vnd: Some(group),
        });
    }

    Checked {
        stops,
        cost,
        violations,
        warnings,
        advice: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::{
        agent::model::{MenuItem, Place, TravelTime, parse_day, parse_hhmm, parse_hours_time},
        plans::validator::MAX_VND,
    };

    fn hours(ranges: &[(&str, &str)]) -> Vec<Vec<String>> {
        ranges
            .iter()
            .map(|(a, b)| vec![a.to_string(), b.to_string()])
            .collect()
    }

    /// `fri` and `sat` as given, every other day closed.
    fn place(id: &str, fri: &[(&str, &str)], sat: &[(&str, &str)]) -> Place {
        let mut opening_hours = HashMap::new();
        for k in ["mon", "tue", "wed", "thu", "sun"] {
            opening_hours.insert(k.to_string(), Vec::new());
        }
        opening_hours.insert("fri".into(), hours(fri));
        opening_hours.insert("sat".into(), hours(sat));
        Place {
            id: id.into(),
            name: format!("Điểm {id}"),
            category: "nightlife".into(),
            district: "Quận 1".into(),
            indoor_outdoor: "indoor".into(),
            ticket_price_vnd: Some(0),
            price_level: 2,
            typical_duration_min: 60,
            opening_hours,
            interests: vec![],
        }
    }

    fn item(place: &str, n: u32, price: i64) -> MenuItem {
        MenuItem {
            item_id: format!("{place}-m{n}"),
            place_id: place.into(),
            name: format!("Món {n}"),
            kind: "food".into(),
            price_vnd: price,
        }
    }

    /// 2026-12-05 is a Saturday.
    fn request(start: &str, end: &str, budget: i64) -> TripRequest {
        TripRequest {
            day: "2026-12-05".into(),
            start: start.into(),
            end: end.into(),
            people: 4,
            budget_per_person_vnd: budget,
            interests: vec![],
            group_budget_vnd: None,
            member_caps_vnd: vec![],
        }
    }

    fn data() -> PlaceData {
        PlaceData::new(
            vec![
                place("p098", &[("14:00", "26:00")], &[("14:00", "26:00")]),
                place("p099", &[("17:00", "26:00")], &[]),
                place("p001", &[("07:30", "17:30")], &[("07:30", "17:30")]),
            ],
            vec![item("p098", 1, 120_000), item("p001", 1, 60_000)],
            vec![
                TravelTime {
                    from_place_id: "p001".into(),
                    to_place_id: "p098".into(),
                    minutes: 12,
                },
                TravelTime {
                    from_place_id: "p098".into(),
                    to_place_id: "p001".into(),
                    minutes: 12,
                },
            ],
        )
    }

    fn all() -> HashSet<String> {
        ["p001", "p098", "p099"].map(String::from).into()
    }

    fn stop(place: &str, start: &str, end: &str, items: &[(&str, i64)]) -> DraftStop {
        DraftStop {
            place_id: place.into(),
            start: parse_hhmm(start).unwrap(),
            end: parse_hhmm(end).unwrap(),
            items: items
                .iter()
                .map(|(id, q)| DraftItem {
                    item_id: id.to_string(),
                    quantity: *q,
                })
                .collect(),
        }
    }

    #[test]
    fn a_range_past_midnight_holds_late_evening_and_the_next_morning() {
        let late = [(
            parse_hours_time("17:00").unwrap(),
            parse_hours_time("26:00").unwrap(),
        )];
        assert!(within_opening_hours(&late, &[], 22 * 60, 23 * 60 + 30));
        // Saturday 00:30–01:30 is still Friday's 17:00–26:00.
        assert!(within_opening_hours(&[], &late, 30, 90));
        assert!(!within_opening_hours(&[], &late, 90, 150));
        assert!(!within_opening_hours(&late, &[], 16 * 60, 18 * 60));

        let r = request("09:00", "23:59", 1_000_000);
        let checked = check(&r, &[stop("p098", "22:00", "23:30", &[])], &all(), &data());
        assert_eq!(checked.rule_codes(), Vec::<&str>::new());
    }

    #[test]
    fn a_closed_day_is_outside_opening_hours() {
        // p099 has `"sat": []`.
        let r = request("09:00", "23:00", 1_000_000);
        let checked = check(&r, &[stop("p099", "18:00", "19:00", &[])], &all(), &data());
        assert_eq!(checked.rule_codes(), vec!["outside-opening-hours"]);
        assert_eq!(checked.violations[0].place_id.as_deref(), Some("p099"));
    }

    #[test]
    fn a_gap_equal_to_the_travel_time_is_enough() {
        let r = request("09:00", "21:00", 1_000_000);
        let roomy = [
            stop("p001", "09:00", "10:00", &[("p001-m1", 1)]),
            stop("p098", "14:00", "15:00", &[]),
        ];
        assert!(check(&r, &roomy, &all(), &data()).violations.is_empty());

        let tight = [
            stop("p001", "13:00", "13:49", &[]),
            stop("p098", "14:00", "15:00", &[]),
        ];
        let checked = check(&r, &tight, &all(), &data());
        assert_eq!(checked.rule_codes(), vec!["travel-too-long"]);
        assert_eq!(checked.stops[1].travel_minutes_from_previous, Some(12));

        let exact = [
            stop("p001", "13:00", "13:48", &[]),
            stop("p098", "14:00", "15:00", &[]),
        ];
        assert!(check(&r, &exact, &all(), &data()).violations.is_empty());
    }

    #[test]
    fn money_saturates_at_2_pow_53_minus_1_and_is_over_any_budget() {
        let mut d = data();
        d.menus
            .get_mut("p001")
            .unwrap()
            .push(item("p001", 2, i64::MAX));
        let r = request("09:00", "21:00", MAX_VND);
        let checked = check(
            &r,
            &[
                stop("p001", "09:00", "10:00", &[("p001-m2", 20), ("p001-m1", 1)]),
                stop("p098", "14:00", "15:00", &[("p098-m1", 20)]),
            ],
            &all(),
            &d,
        );
        assert_eq!(checked.stops[0].cost_per_person_vnd, MAX_VND);
        assert_eq!(checked.cost.per_person_vnd, MAX_VND);
        assert_eq!(checked.cost.total_vnd, MAX_VND);
        // Equal to the budget is allowed.
        assert!(checked.violations.is_empty());

        let r = request("09:00", "21:00", 500_000);
        let checked = check(
            &r,
            &[stop("p001", "09:00", "10:00", &[("p001-m2", 1)])],
            &all(),
            &d,
        );
        let over = checked.violations.last().unwrap();
        assert_eq!(over.rule, "over-budget");
        assert_eq!(
            (over.amount_vnd, over.limit_vnd),
            (Some(MAX_VND), Some(500_000))
        );
        assert_eq!(over.place_id, None);
    }

    #[test]
    fn unknown_places_and_items_are_dropped_and_rules_follow_stop_order() {
        let r = request("09:00", "21:00", 100_000);
        let allowed: HashSet<String> = ["p001", "p098"].map(String::from).into();
        let checked = check(
            &r,
            &[
                stop("p098", "09:30", "10:30", &[("p098-m1", 1)]),
                stop("p001", "08:00", "09:40", &[("p001-m9", 1), ("p001-m1", 1)]),
                stop("p099", "18:00", "19:00", &[]),
            ],
            &allowed,
            &data(),
        );
        assert_eq!(
            checked.rule_codes(),
            vec![
                "unknown-item",
                "outside-trip-window",
                "overlap",
                "outside-opening-hours",
                "travel-too-long",
                "unknown-place",
                "over-budget",
            ]
        );
        let ids: Vec<&str> = checked.stops.iter().map(|s| s.place_id.as_str()).collect();
        assert_eq!(ids, vec!["p001", "p098"]);
        assert_eq!(checked.stops[0].items.len(), 1);
        assert_eq!(checked.cost.per_person_vnd, 180_000);
        assert_eq!(checked.cost.total_vnd, 720_000);
    }

    #[test]
    fn a_long_stop_overlaps_every_stop_it_contains() {
        let open = [("07:30", "17:30")];
        let data = PlaceData::new(
            vec![
                place("p001", &open, &open),
                place("p002", &open, &open),
                place("p003", &open, &open),
            ],
            vec![],
            vec![],
        );
        let allowed: HashSet<String> = ["p001", "p002", "p003"].map(String::from).into();
        let r = request("09:00", "21:00", 1_000_000);
        let checked = check(
            &r,
            &[
                stop("p001", "09:00", "15:00", &[]),
                stop("p002", "10:00", "11:00", &[]),
                stop("p003", "11:30", "12:00", &[]),
            ],
            &allowed,
            &data,
        );
        assert_eq!(checked.rule_codes(), vec!["overlap", "overlap"]);
        let flagged: Vec<Option<&str>> = checked
            .violations
            .iter()
            .map(|v| v.place_id.as_deref())
            .collect();
        assert_eq!(flagged, vec![Some("p002"), Some("p003")]);
        assert!(checked.violations[1].message.contains("15:00"));
    }

    #[test]
    fn repeated_items_merge_and_their_quantity_caps_at_20() {
        let item = |id: &str, quantity: i64| DraftItem {
            item_id: id.into(),
            quantity,
        };
        let merged = merge_items(vec![
            item("p001-m1", 2),
            item("p001-m2", 1),
            item("p001-m1", 3),
            item("p001-m2", 19),
            item("p001-m2", 5),
        ]);
        assert_eq!(merged, vec![item("p001-m1", 5), item("p001-m2", 20)]);
    }

    #[test]
    fn utf16_bounds_count_an_astral_character_twice() {
        use crate::agent::model::{truncate_utf16, utf16_len};
        assert_eq!(utf16_len("ệ"), 1);
        assert_eq!(utf16_len("😀"), 2);
        let text = format!("{}😀", "a".repeat(299));
        assert_eq!(text.chars().count(), 300);
        assert_eq!(truncate_utf16(&text, 300), "a".repeat(299));
        assert_eq!(truncate_utf16("ab😀", 4), "ab😀");
        assert_eq!(truncate_utf16("ab😀", 3), "ab");
    }

    #[test]
    fn times_and_days_have_one_exact_shape() {
        assert_eq!(parse_hhmm("09:05"), Some(545));
        for bad in ["9:05", "24:00", "09:60", " 9:05", "0905", "+9:05"] {
            assert_eq!(parse_hhmm(bad), None, "{bad}");
        }
        assert_eq!(parse_hours_time("26:00"), Some(1560));
        assert!(parse_day("2026-12-05").is_some());
        for bad in ["2026-02-30", "2026-1-05", "+999-12-06", "2026/12/05"] {
            assert!(parse_day(bad).is_none(), "{bad}");
        }
        assert_eq!(vnd(520_000), "520.000đ");
        assert_eq!(vnd(1_234_567), "1.234.567đ");
    }

    // ---------- rain-outdoor and the group amounts (section 4.5) ----------

    /// `data()` with p001 outdoors.
    fn outdoor_data() -> PlaceData {
        let mut data = data();
        data.places.get_mut("p001").unwrap().indoor_outdoor = "outdoor".into();
        data
    }

    /// Rain of `percent` in the hours given, dry otherwise.
    fn rain(hours: &[usize], percent: u8) -> Rain {
        let mut by_hour = [0u8; 24];
        for h in hours {
            by_hour[*h] = percent;
        }
        Rain { by_hour }
    }

    fn rules(
        request: &TripRequest,
        data: &PlaceData,
        draft: &[DraftStop],
        r: Option<&Rain>,
    ) -> Vec<&'static str> {
        check_with(request, draft, &all(), data, r).rule_codes()
    }

    #[test]
    fn an_outdoor_stop_in_an_hour_above_60_percent_is_rain_outdoor() {
        let req = request("08:00", "21:00", 500_000);
        let draft = [stop("p001", "13:00", "15:00", &[])];
        let wet = rain(&[14], 61);
        let checked = check_with(&req, &draft, &all(), &outdoor_data(), Some(&wet));
        assert_eq!(checked.rule_codes(), ["rain-outdoor"]);
        assert_eq!(checked.violations[0].place_id.as_deref(), Some("p001"));
        assert!(checked.violations[0].message.contains("14:00"));
        // The stop stays in the schedule: the rule reports, it does not drop.
        assert_eq!(checked.stops.len(), 1);
    }

    #[test]
    fn exactly_60_percent_is_allowed() {
        let req = request("08:00", "21:00", 500_000);
        let draft = [stop("p001", "13:00", "15:00", &[])];
        assert!(rules(&req, &outdoor_data(), &draft, Some(&rain(&[13, 14], 60))).is_empty());
    }

    #[test]
    fn rain_outside_the_stop_or_on_an_indoor_stop_is_no_violation() {
        let req = request("08:00", "21:00", 500_000);
        let draft = [stop("p001", "13:00", "15:00", &[])];
        // 15:00 is when the stop ends: that hour is not touched; 12:00 is before it starts.
        assert!(rules(&req, &outdoor_data(), &draft, Some(&rain(&[12, 15], 90))).is_empty());
        // The same wet hour, but the place is indoors.
        assert!(rules(&req, &data(), &draft, Some(&rain(&[14], 90))).is_empty());
    }

    #[test]
    fn a_stop_that_ends_inside_an_hour_touches_that_hour() {
        let req = request("08:00", "21:00", 500_000);
        let draft = [stop("p001", "13:00", "15:01", &[])];
        assert_eq!(
            rules(&req, &outdoor_data(), &draft, Some(&rain(&[15], 90))),
            ["rain-outdoor"]
        );
    }

    #[test]
    fn without_a_forecast_the_rain_rule_does_not_run() {
        let req = request("08:00", "21:00", 500_000);
        let draft = [stop("p001", "13:00", "15:00", &[])];
        assert!(rules(&req, &outdoor_data(), &draft, None).is_empty());
        assert!(
            check(&req, &draft, &all(), &outdoor_data())
                .violations
                .is_empty()
        );
    }

    fn warning_codes(checked: &Checked) -> Vec<&'static str> {
        checked.warnings.iter().map(|w| w.rule).collect()
    }

    #[test]
    fn without_a_forecast_an_outdoor_stop_is_a_rain_unchecked_warning() {
        let req = request("08:00", "21:00", 500_000);
        let draft = [stop("p001", "13:00", "15:00", &[])];
        let checked = check_with(&req, &draft, &all(), &outdoor_data(), None);
        assert!(checked.violations.is_empty());
        assert_eq!(warning_codes(&checked), ["rain-unchecked"]);
        assert_eq!(checked.warnings[0].place_id.as_deref(), Some("p001"));
        assert!(checked.warnings[0].message.contains(&req.day));
    }

    #[test]
    fn an_indoor_stop_or_a_forecast_day_has_no_rain_warning() {
        let req = request("08:00", "21:00", 500_000);
        let draft = [stop("p001", "13:00", "15:00", &[])];
        assert!(
            check_with(&req, &draft, &all(), &data(), None)
                .warnings
                .is_empty()
        );
        let dry = rain(&[], 0);
        let checked = check_with(&req, &draft, &all(), &outdoor_data(), Some(&dry));
        assert!(checked.warnings.is_empty());
        let wet = rain(&[14], 90);
        let checked = check_with(&req, &draft, &all(), &outdoor_data(), Some(&wet));
        assert!(checked.warnings.is_empty());
    }

    #[test]
    fn rain_outdoor_comes_before_the_amounts() {
        let req = request("08:00", "21:00", 10_000);
        let draft = [stop("p001", "13:00", "15:00", &[("p001-m1", 1)])];
        assert_eq!(
            rules(&req, &outdoor_data(), &draft, Some(&rain(&[13], 80))),
            ["rain-outdoor", "over-budget"]
        );
    }

    #[test]
    fn the_lowest_member_cap_is_the_per_person_limit() {
        let mut req = request("08:00", "21:00", 500_000);
        req.member_caps_vnd = vec![200_000, 50_000];
        let draft = [stop("p001", "09:00", "10:00", &[("p001-m1", 1)])];
        let checked = check(&req, &draft, &all(), &data());
        assert_eq!(checked.rule_codes(), ["over-budget"]);
        assert_eq!(checked.cost.budget_per_person_vnd, 50_000);
        assert_eq!(checked.violations[0].amount_vnd, Some(60_000));
        assert_eq!(checked.violations[0].limit_vnd, Some(50_000));
        // A cap equal to the cost is allowed.
        req.member_caps_vnd = vec![60_000];
        assert!(check(&req, &draft, &all(), &data()).violations.is_empty());
    }

    #[test]
    fn a_cap_above_the_budget_does_not_raise_the_limit() {
        let mut req = request("08:00", "21:00", 50_000);
        req.member_caps_vnd = vec![900_000];
        let draft = [stop("p001", "09:00", "10:00", &[("p001-m1", 1)])];
        let checked = check(&req, &draft, &all(), &data());
        assert_eq!(checked.rule_codes(), ["over-budget"]);
        assert_eq!(checked.cost.budget_per_person_vnd, 50_000);
    }

    #[test]
    fn a_total_above_the_group_budget_is_over_group_budget() {
        // 4 people at 60.000 each: 240.000 in all.
        let mut req = request("08:00", "21:00", 500_000);
        req.group_budget_vnd = Some(239_999);
        let draft = [stop("p001", "09:00", "10:00", &[("p001-m1", 1)])];
        let checked = check(&req, &draft, &all(), &data());
        assert_eq!(checked.rule_codes(), ["over-group-budget"]);
        assert_eq!(checked.cost.group_budget_vnd, Some(239_999));
        assert_eq!(checked.violations[0].amount_vnd, Some(240_000));
        assert_eq!(checked.violations[0].limit_vnd, Some(239_999));
        // Equal is allowed, and without a group total the cost has no such member.
        req.group_budget_vnd = Some(240_000);
        assert!(check(&req, &draft, &all(), &data()).violations.is_empty());
        req.group_budget_vnd = None;
        assert_eq!(
            check(&req, &draft, &all(), &data()).cost.group_budget_vnd,
            None
        );
    }

    #[test]
    fn over_group_budget_is_the_last_violation() {
        let mut req = request("08:00", "21:00", 10_000);
        req.group_budget_vnd = Some(1);
        let draft = [stop("p001", "09:00", "10:00", &[("p001-m1", 1)])];
        assert_eq!(
            check(&req, &draft, &all(), &data()).rule_codes(),
            ["over-budget", "over-group-budget"]
        );
    }

    #[test]
    fn the_folded_limit_keeps_all_three_amounts() {
        let mut req = request("08:00", "21:00", 500_000);
        assert_eq!(req.folded_limit(), 500_000);
        req.member_caps_vnd = vec![300_000];
        assert_eq!(req.folded_limit(), 300_000);
        // 4 people, 1.000.003 in all: 250.000 each, rounded down.
        req.group_budget_vnd = Some(1_000_003);
        assert_eq!(req.folded_limit(), 250_000);
    }
}
