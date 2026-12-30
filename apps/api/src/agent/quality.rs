//! "Ngày đi hợp lý" of docs/contract/agent.md section 4.5: what makes a schedule that passes
//! every rule still a poor day (a meal skipped, places to eat one after the other, hours left
//! empty, a stay far past the usual, a route that doubles back, most of the budget unspent).
//! Pure code over a checked schedule. Its findings are advice, never violations: they do not
//! change `complete`. Also the meals of a trip, which the top-up of section 4.1 reads, and the
//! shortest order through a set of places, which `get_travel_time` answers (section 4.4).

use super::{
    model::{Place, PlaceData, StopView, TripRequest, Violation, format_hhmm, parse_hhmm, vnd},
    validator::Checked,
};

/// A meal of the day (section 4.5). Times are minutes since midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meal {
    /// `trưa` or `tối`, as the messages name it.
    pub name: &'static str,
    /// The trip has the meal when its hours hold these minutes whole.
    needs: (u32, u32),
    /// When the meal is eaten.
    pub window: (u32, u32),
}

/// Lunch, then dinner: the order of the advice and of the top-up.
pub const MEALS: [Meal; 2] = [
    Meal {
        name: "trưa",
        needs: (11 * 60 + 30, 13 * 60),
        window: (11 * 60, 13 * 60 + 30),
    },
    Meal {
        name: "tối",
        needs: (18 * 60 + 30, 20 * 60),
        window: (18 * 60, 20 * 60 + 30),
    },
];

/// A stop serves a meal when it lies this long inside the meal's window with a food item.
const MEAL_STOP_MIN: u32 = 20;
/// A place can serve a meal when it is open this long in a row inside the meal's window.
const MEAL_OPEN_MIN: u32 = 30;
/// `meal-missing` names at most this many unused places.
const MEAL_NAMES_MAX: usize = 3;
/// `eating-in-a-row`: two places to eat with fewer minutes than this from the end of one to the
/// start of the next.
const MEALS_APART_MIN: u32 = 120;
/// `idle-gap`: more free minutes than this, at the start, between two stops or at the end.
const IDLE_MAX: u32 = 60;
/// `long-stay`: a stop longer than this many times the place's typical duration.
const LONG_STAY_TIMES: u32 = 2;
/// `route-detour`: the schedule's rides are at least this many minutes over the shortest order,
/// and at least a fifth longer. Less is not worth a change of route.
const DETOUR_MIN: i64 = 10;
/// `shortestOrder` and `route-detour` are worked out for at most this many places.
pub const SHORTEST_ORDER_MAX: usize = 12;

impl Meal {
    /// Whether a trip of these hours has the meal.
    pub fn in_trip(&self, (start, end): (u32, u32)) -> bool {
        start <= self.needs.0 && end >= self.needs.1
    }

    /// Minutes of `from..until` inside the meal's window.
    fn overlap(&self, from: u32, until: u32) -> u32 {
        until
            .min(self.window.1)
            .saturating_sub(from.max(self.window.0))
    }

    /// Whether a place with these opening ranges of the day can serve the meal: open at least
    /// 30 minutes in a row inside the meal's window, within the trip's hours.
    pub fn open_for(&self, ranges: &[(u32, u32)], (start, end): (u32, u32)) -> bool {
        let (from, until) = (self.window.0.max(start), self.window.1.min(end));
        ranges
            .iter()
            .any(|&(open, close)| close.min(until).saturating_sub(open.max(from)) >= MEAL_OPEN_MIN)
    }

    /// `bữa trưa (khoảng 11:00–13:30)`.
    fn label(&self) -> String {
        format!(
            "bữa {} (khoảng {}–{})",
            self.name,
            format_hhmm(self.window.0),
            format_hhmm(self.window.1)
        )
    }
}

/// The meals a trip has, lunch first.
pub fn meals_of(request: &TripRequest) -> Vec<Meal> {
    MEALS
        .into_iter()
        .filter(|m| m.in_trip(request.window()))
        .collect()
}

/// Section 4.1 "Bữa ăn": a place the top-up counts and adds as somewhere to eat a meal.
pub fn is_eatery(place: &Place) -> bool {
    matches!(place.category.as_str(), "restaurant" | "street_food")
}

/// The order through all `n` nodes with the fewest total minutes, and that total (section 4.4
/// `shortestOrder`). `minutes(a, b)` is the ride from node `a` to node `b`. On a tie the order
/// whose first differing node has the smaller index. `None` for more than 12 nodes or when a
/// ride between two of them is unknown.
pub fn shortest_order(
    n: usize,
    minutes: impl Fn(usize, usize) -> Option<i64>,
) -> Option<(Vec<usize>, i64)> {
    if n > SHORTEST_ORDER_MAX {
        return None;
    }
    if n == 0 {
        return Some((Vec::new(), 0));
    }
    let mut ride = vec![vec![0i64; n]; n];
    for (a, row) in ride.iter_mut().enumerate() {
        for (b, cell) in row.iter_mut().enumerate() {
            if a != b {
                *cell = minutes(a, b)?.max(0);
            }
        }
    }
    let full = (1usize << n) - 1;
    // rest[seen][at]: the fewest minutes to visit every node outside `seen`, standing at `at`.
    let mut rest = vec![vec![0i64; n]; full + 1];
    for seen in (1..full).rev() {
        for at in (0..n).filter(|at| seen & (1 << at) != 0) {
            let best = (0..n)
                .filter(|next| seen & (1 << next) == 0)
                .map(|next| ride[at][next].saturating_add(rest[seen | (1 << next)][next]))
                .min()
                .unwrap_or(0);
            rest[seen][at] = best;
        }
    }
    let total = (0..n).map(|first| rest[1 << first][first]).min()?;
    let mut at = (0..n).find(|&first| rest[1 << first][first] == total)?;
    let mut seen = 1 << at;
    let mut order = vec![at];
    while seen != full {
        let next = (0..n).find(|&next| {
            seen & (1 << next) == 0
                && ride[at][next].saturating_add(rest[seen | (1 << next)][next]) == rest[seen][at]
        })?;
        seen |= 1 << next;
        at = next;
        order.push(next);
    }
    Some((order, total))
}

/// A stop of the checked schedule with its hours in minutes.
struct Timed<'a> {
    view: &'a StopView,
    start: u32,
    end: u32,
}

fn advice(rule: &'static str, message: String, place_id: Option<&str>) -> Violation {
    Violation {
        rule,
        message,
        place_id: place_id.map(str::to_string),
        amount_vnd: None,
        limit_vnd: None,
    }
}

fn is_food(data: &PlaceData, place_id: &str, item_id: &str) -> bool {
    data.item(place_id, item_id)
        .is_some_and(|m| m.kind == "food")
}

fn has_food(data: &PlaceData, place_id: &str) -> bool {
    data.menus
        .get(place_id)
        .is_some_and(|menu| menu.iter().any(|m| m.kind == "food"))
}

/// Section 4.5 "Ngày đi hợp lý" on a checked schedule, in the order of the section's table.
/// `chosen` is the request's `placeIds`, in its order. A schedule without a stop gets no advice.
pub fn advise(
    request: &TripRequest,
    checked: &Checked,
    chosen: &[String],
    data: &PlaceData,
) -> Vec<Violation> {
    let stops: Vec<Timed<'_>> = checked
        .stops
        .iter()
        .filter_map(|view| {
            Some(Timed {
                view,
                start: parse_hhmm(&view.start)?,
                end: parse_hhmm(&view.end)?,
            })
        })
        .collect();
    if stops.is_empty() {
        return Vec::new();
    }
    let trip = request.window();
    let (today, _) = request.weekday_keys().unwrap_or(("", ""));
    let mut out = Vec::new();

    // meal-missing
    for meal in meals_of(request) {
        let served = stops.iter().any(|s| {
            meal.overlap(s.start, s.end) >= MEAL_STOP_MIN
                && s.view
                    .items
                    .iter()
                    .any(|i| is_food(data, &s.view.place_id, &i.item_id))
        });
        if served {
            continue;
        }
        // The chosen places the schedule left out that could serve it: the places to eat before
        // a café or another place that happens to sell food, each group in the order of `placeIds`.
        let mut able: Vec<&Place> = chosen
            .iter()
            .filter(|id| !stops.iter().any(|s| &s.view.place_id == *id))
            .filter_map(|id| data.places.get(id))
            .filter(|p| has_food(data, &p.id) && meal.open_for(&p.ranges(today), trip))
            .collect();
        able.sort_by_key(|p| !is_eatery(p));
        let names: Vec<&str> = able
            .iter()
            .take(MEAL_NAMES_MAX)
            .map(|p| p.name.as_str())
            .collect();
        let message = if names.is_empty() {
            format!(
                "Lịch chưa có {}: các điểm đã chọn không còn điểm nào có món ăn mở giờ đó.",
                meal.label()
            )
        } else {
            format!(
                "Lịch chưa có {}. Điểm chưa dùng có món ăn mở giờ đó: {}.",
                meal.label(),
                names.join(", ")
            )
        };
        out.push(advice("meal-missing", message, None));
    }

    // eating-in-a-row: two places to eat too close, two cafés one after the other. Each stop is
    // looked at as the later of its pair, so the advice follows the order of the schedule.
    let category = |s: &Timed<'_>| {
        data.places
            .get(&s.view.place_id)
            .map_or("", |p| p.category.as_str())
    };
    let eats = |s: &Timed<'_>| matches!(category(s), "restaurant" | "street_food");
    for (at, later) in stops.iter().enumerate().skip(1) {
        let before = &stops[..at];
        if eats(later)
            && let Some(earlier) = before.iter().rev().find(|s| eats(s))
        {
            let apart = later.start.saturating_sub(earlier.end);
            if apart < MEALS_APART_MIN {
                out.push(advice(
                    "eating-in-a-row",
                    format!(
                        "{} và {} là hai điểm ăn chỉ cách nhau {apart} phút: mỗi bữa một điểm ăn \
                         là đủ, bỏ một điểm hoặc dời sang bữa khác.",
                        earlier.view.name, later.view.name
                    ),
                    Some(&later.view.place_id),
                ));
            }
        }
        if category(later) == "cafe"
            && let Some(earlier) = before.last().filter(|s| category(s) == "cafe")
        {
            out.push(advice(
                "eating-in-a-row",
                format!(
                    "{} và {} là hai quán cà phê liền nhau: xen một điểm khác loại vào giữa hoặc \
                     bỏ một quán.",
                    earlier.view.name, later.view.name
                ),
                Some(&later.view.place_id),
            ));
        }
    }

    // idle-gap: the start, each pair of neighbours, the end.
    if let Some(first) = stops.first() {
        let late = first.start.saturating_sub(trip.0);
        if late > IDLE_MAX {
            out.push(advice(
                "idle-gap",
                format!(
                    "Lịch bắt đầu lúc {}, sau giờ bắt đầu chuyến đi {} tới {late} phút.",
                    format_hhmm(first.start),
                    request.start
                ),
                None,
            ));
        }
    }
    for pair in stops.windows(2) {
        let [before, after] = pair else { continue };
        let ride = after.view.travel_minutes_from_previous.unwrap_or(0).max(0);
        let ride = u32::try_from(ride).unwrap_or(u32::MAX);
        let free = after.start.saturating_sub(before.end).saturating_sub(ride);
        if free > IDLE_MAX {
            out.push(advice(
                "idle-gap",
                format!(
                    "Từ {} tới {} lịch trống {free} phút ngoài {ride} phút đi xe.",
                    format_hhmm(before.end),
                    format_hhmm(after.start)
                ),
                Some(&after.view.place_id),
            ));
        }
    }
    let last_end = stops.iter().map(|s| s.end).max().unwrap_or(trip.1);
    let early = trip.1.saturating_sub(last_end);
    if early > IDLE_MAX {
        out.push(advice(
            "idle-gap",
            format!(
                "Lịch kết thúc lúc {}, còn trống {early} phút tới giờ kết thúc chuyến đi {}.",
                format_hhmm(last_end),
                request.end
            ),
            None,
        ));
    }

    // long-stay
    for s in &stops {
        let Some(place) = data.places.get(&s.view.place_id) else {
            continue;
        };
        let usual = u32::try_from(place.typical_duration_min).unwrap_or(0);
        let stay = s.end.saturating_sub(s.start);
        if usual > 0 && stay > usual.saturating_mul(LONG_STAY_TIMES) {
            out.push(advice(
                "long-stay",
                format!(
                    "Ở {} {stay} phút, hơn gấp đôi thời gian thường ở đó ({usual} phút).",
                    place.name
                ),
                Some(&place.id),
            ));
        }
    }

    // route-detour
    if (3..=SHORTEST_ORDER_MAX).contains(&stops.len()) {
        let ride = |a: usize, b: usize| {
            let (from, to) = (stops.get(a)?, stops.get(b)?);
            data.minutes(&from.view.place_id, &to.view.place_id)
        };
        if let Some((order, best)) = shortest_order(stops.len(), ride) {
            let current = (1..stops.len())
                .filter_map(|i| ride(i - 1, i))
                .fold(0i64, |sum, m| sum.saturating_add(m.max(0)));
            if current.saturating_sub(best) >= DETOUR_MIN
                && current.saturating_mul(5) >= best.saturating_mul(6)
            {
                let names: Vec<&str> = order
                    .iter()
                    .filter_map(|&i| stops.get(i))
                    .map(|s| s.view.name.as_str())
                    .collect();
                out.push(advice(
                    "route-detour",
                    format!(
                        "Thứ tự hiện tại đi xe tổng {current} phút; thứ tự {} chỉ {best} phút, \
                         nếu giờ mở cửa và bữa ăn cho phép.",
                        names.join(" → ")
                    ),
                    None,
                ));
            }
        }
    }

    // budget-underused: under 80% of the per-person amount in force.
    let limit = request.folded_limit();
    let spent = checked.cost.per_person_vnd;
    if limit > 0 && spent.saturating_mul(5) < limit.saturating_mul(4) {
        out.push(advice(
            "budget-underused",
            format!(
                "Mỗi người mới chi {} trên mức {}: còn chọn được món đặc trưng hơn hoặc thêm điểm \
                 tham quan, vui chơi; không thêm bữa ăn chỉ để tiêu cho đủ.",
                vnd(spent),
                vnd(limit)
            ),
            None,
        ));
    }

    out
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::*;
    use crate::agent::{
        model::{MenuItem, TravelTime},
        validator::{DraftItem, DraftStop, check},
    };

    fn place(id: &str, category: &str, hours: (&str, &str), usual: i64) -> Place {
        let mut opening_hours = HashMap::new();
        for key in ["mon", "tue", "wed", "thu", "fri", "sat", "sun"] {
            opening_hours.insert(
                key.to_string(),
                vec![vec![hours.0.to_string(), hours.1.to_string()]],
            );
        }
        Place {
            id: id.into(),
            name: format!("Điểm {id}"),
            category: category.into(),
            district: "Quận 1".into(),
            indoor_outdoor: "indoor".into(),
            ticket_price_vnd: None,
            price_level: 1,
            typical_duration_min: usual,
            opening_hours,
            interests: Vec::new(),
        }
    }

    fn item(place: &str, n: u32, kind: &str, price: i64) -> MenuItem {
        MenuItem {
            item_id: format!("{place}-m{n}"),
            place_id: place.into(),
            name: format!("Món {n}"),
            kind: kind.into(),
            price_vnd: price,
        }
    }

    /// p001 a museum, p002 and p003 places to eat, p004 and p005 cafés; every ride is 10 minutes
    /// but p001 ↔ p004, which is 2.
    fn data() -> PlaceData {
        data_with(10)
    }

    /// `data` with every ride but p001 ↔ p004 taking `far` minutes.
    fn data_with(far: i64) -> PlaceData {
        data_of(|from, to| match (from, to) {
            ("p001", "p004") | ("p004", "p001") => 2,
            _ => far,
        })
    }

    /// The five places with `ride(from, to)` minutes between each two.
    fn data_of(ride: impl Fn(&str, &str) -> i64) -> PlaceData {
        let ids = ["p001", "p002", "p003", "p004", "p005"];
        let mut travel = Vec::new();
        for from in ids {
            for to in ids {
                if from != to {
                    travel.push(TravelTime {
                        from_place_id: from.into(),
                        to_place_id: to.into(),
                        minutes: ride(from, to),
                    });
                }
            }
        }
        PlaceData::new(
            vec![
                place("p001", "museum", ("08:00", "21:00"), 60),
                place("p002", "restaurant", ("10:00", "22:00"), 60),
                place("p003", "street_food", ("16:00", "22:00"), 60),
                place("p004", "cafe", ("07:00", "22:00"), 60),
                place("p005", "cafe", ("07:00", "22:00"), 60),
            ],
            vec![
                item("p001", 1, "ticket", 50_000),
                item("p002", 1, "food", 100_000),
                item("p002", 2, "drink", 20_000),
                item("p003", 1, "food", 80_000),
                item("p004", 1, "drink", 40_000),
                item("p005", 1, "drink", 30_000),
            ],
            travel,
        )
    }

    fn request(start: &str, end: &str, budget: i64) -> TripRequest {
        TripRequest {
            day: "2026-12-05".into(),
            start: start.into(),
            end: end.into(),
            people: 2,
            budget_per_person_vnd: budget,
            interests: Vec::new(),
            group_budget_vnd: None,
            member_caps_vnd: Vec::new(),
        }
    }

    fn stop(place: &str, start: &str, end: &str, item: u32) -> DraftStop {
        DraftStop {
            place_id: place.into(),
            start: parse_hhmm(start).unwrap(),
            end: parse_hhmm(end).unwrap(),
            items: vec![DraftItem {
                item_id: format!("{place}-m{item}"),
                quantity: 1,
            }],
        }
    }

    fn advised(request: &TripRequest, draft: &[DraftStop]) -> Vec<Violation> {
        advised_in(&data(), request, draft)
    }

    fn advised_in(data: &PlaceData, request: &TripRequest, draft: &[DraftStop]) -> Vec<Violation> {
        // The request's `placeIds`, the last place first: the names follow this order.
        let chosen: Vec<String> = ["p005", "p004", "p003", "p002", "p001"]
            .map(String::from)
            .to_vec();
        let allowed: HashSet<String> = chosen.iter().cloned().collect();
        let checked = check(request, draft, &allowed, data);
        assert_eq!(checked.violations, [], "the draft passes the rules");
        advise(request, &checked, &chosen, data)
    }

    fn rules(found: &[Violation]) -> Vec<&'static str> {
        found.iter().map(|v| v.rule).collect()
    }

    #[test]
    fn a_day_with_both_meals_is_only_told_its_empty_afternoon() {
        // 08:00–21:00 at 270.000đ of 300.000đ: both meals, the short route, no long stay.
        let found = advised(
            &request("08:00", "21:00", 300_000),
            &[
                stop("p004", "08:00", "09:30", 1),
                stop("p001", "09:35", "11:30", 1),
                stop("p002", "11:40", "13:00", 1),
                stop("p003", "18:30", "20:15", 1),
            ],
        );
        assert_eq!(rules(&found), ["idle-gap"]);
        assert_eq!(
            found[0].message,
            "Từ 13:00 tới 18:30 lịch trống 320 phút ngoài 10 phút đi xe."
        );
        assert_eq!(found[0].place_id.as_deref(), Some("p003"));
    }

    #[test]
    fn a_meal_needs_a_food_item_inside_its_window() {
        let trip = request("08:00", "21:00", 1_000_000);
        // A drink at the restaurant at noon is no lunch; nothing at all in the evening.
        let found = advised(
            &trip,
            &[
                stop("p001", "08:00", "09:00", 1),
                stop("p002", "12:00", "13:00", 2),
            ],
        );
        let meals: Vec<&str> = found
            .iter()
            .filter(|v| v.rule == "meal-missing")
            .map(|v| v.message.as_str())
            .collect();
        assert_eq!(
            meals,
            [
                "Lịch chưa có bữa trưa (khoảng 11:00–13:30): các điểm đã chọn không còn điểm nào \
                 có món ăn mở giờ đó.",
                "Lịch chưa có bữa tối (khoảng 18:00–20:30). Điểm chưa dùng có món ăn mở giờ đó: \
                 Điểm p003.",
            ]
        );
    }

    #[test]
    fn a_missing_meal_names_the_places_to_eat_before_a_cafe_that_sells_food() {
        // Neither place to eat is in the schedule. `placeIds` has the café p005, which sells a
        // cake here, before p003 and p002: the places to eat are named before it all the same,
        // p003 before p002 as in `placeIds`. p003 opens at 16:00, too late for lunch.
        let mut cake = data();
        cake.menus
            .get_mut("p005")
            .expect("the menu of p005")
            .push(item("p005", 2, "food", 45_000));
        let found = advised_in(
            &cake,
            &request("08:00", "21:00", 1_000_000),
            &[
                stop("p001", "08:00", "09:00", 1),
                stop("p004", "12:00", "13:00", 1),
            ],
        );
        let meals: Vec<&str> = found
            .iter()
            .filter(|v| v.rule == "meal-missing")
            .map(|v| v.message.as_str())
            .collect();
        assert_eq!(
            meals,
            [
                "Lịch chưa có bữa trưa (khoảng 11:00–13:30). Điểm chưa dùng có món ăn mở giờ đó: \
                 Điểm p002, Điểm p005.",
                "Lịch chưa có bữa tối (khoảng 18:00–20:30). Điểm chưa dùng có món ăn mở giờ đó: \
                 Điểm p003, Điểm p002, Điểm p005.",
            ]
        );
        assert!(
            found
                .iter()
                .all(|v| v.rule != "meal-missing" || v.place_id.is_none())
        );
    }

    /// The messages of the `eating-in-a-row` advice in `found`.
    fn eating(found: &[Violation]) -> Vec<&str> {
        found
            .iter()
            .filter(|v| v.rule == "eating-in-a-row")
            .map(|v| v.message.as_str())
            .collect()
    }

    #[test]
    fn two_places_to_eat_under_two_hours_apart_are_eating_in_a_row() {
        let found = advised(
            &request("16:00", "20:30", 1_000_000),
            &[
                stop("p003", "16:00", "17:00", 1),
                stop("p002", "17:10", "18:00", 1),
                stop("p001", "18:10", "19:00", 1),
                stop("p004", "19:05", "20:30", 1),
            ],
        );
        assert_eq!(
            eating(&found),
            [
                "Điểm p003 và Điểm p002 là hai điểm ăn chỉ cách nhau 10 phút: mỗi bữa một điểm ăn \
              là đủ, bỏ một điểm hoặc dời sang bữa khác."
            ]
        );
        let pair = found.iter().find(|v| v.rule == "eating-in-a-row").unwrap();
        assert_eq!(pair.place_id.as_deref(), Some("p002"));
    }

    #[test]
    fn a_stop_between_two_places_to_eat_does_not_part_them_but_two_hours_do() {
        let trip = request("10:00", "17:00", 1_000_000);
        // A café between the two: still 70 minutes from the end of one meal to the next.
        let close = advised(
            &trip,
            &[
                stop("p002", "10:00", "11:00", 1),
                stop("p004", "11:10", "12:00", 1),
                stop("p002", "12:10", "13:00", 1),
            ],
        );
        assert_eq!(
            eating(&close),
            [
                "Điểm p002 và Điểm p002 là hai điểm ăn chỉ cách nhau 70 phút: mỗi bữa một điểm ăn \
              là đủ, bỏ một điểm hoặc dời sang bữa khác."
            ]
        );
        // 119 minutes apart is in a row, exactly 120 is not.
        let apart = |next: &str, until: &str| {
            advised(
                &trip,
                &[
                    stop("p002", "10:00", "11:00", 1),
                    stop("p001", "11:10", "12:40", 1),
                    stop("p002", next, until, 1),
                ],
            )
        };
        assert_eq!(eating(&apart("12:59", "14:00")).len(), 1);
        assert_eq!(eating(&apart("13:00", "14:00")).len(), 0);
    }

    #[test]
    fn two_cafes_one_after_the_other_are_eating_in_a_row_a_cafe_after_a_meal_is_not() {
        let found = advised(
            &request("08:00", "12:30", 250_000),
            &[
                stop("p004", "08:00", "09:00", 1),
                stop("p005", "09:10", "10:00", 1),
                stop("p001", "10:10", "11:00", 1),
                stop("p002", "11:10", "12:00", 1),
            ],
        );
        assert_eq!(
            eating(&found),
            [
                "Điểm p004 và Điểm p005 là hai quán cà phê liền nhau: xen một điểm khác loại vào \
              giữa hoặc bỏ một quán."
            ]
        );
        let pair = found.iter().find(|v| v.rule == "eating-in-a-row").unwrap();
        assert_eq!(pair.place_id.as_deref(), Some("p005"));
        // 220.000đ of 250.000đ, no meal in these hours, no empty hour: nothing else is said.
        assert_eq!(rules(&found), ["eating-in-a-row"]);

        // A café right after a meal, or a meal right after a café, is no pair.
        let coffee_after_lunch = advised(
            &request("10:00", "14:00", 200_000),
            &[
                stop("p004", "10:00", "10:50", 1),
                stop("p002", "11:00", "12:00", 1),
                stop("p005", "12:10", "14:00", 1),
            ],
        );
        assert_eq!(
            eating(&coffee_after_lunch).len(),
            0,
            "{coffee_after_lunch:?}"
        );
    }

    #[test]
    fn eating_in_a_row_comes_after_a_missing_meal_and_before_an_empty_hour() {
        // Two cafés in a row from 08:00, nothing after 10:00 of a day that goes on to 21:00.
        let found = advised(
            &request("08:00", "21:00", 1_000_000),
            &[
                stop("p004", "08:00", "09:00", 1),
                stop("p005", "09:10", "10:00", 1),
            ],
        );
        assert_eq!(
            rules(&found),
            [
                "meal-missing",
                "meal-missing",
                "eating-in-a-row",
                "idle-gap",
                "budget-underused"
            ]
        );
    }

    #[test]
    fn a_trip_that_ends_before_dinner_has_no_dinner() {
        let found = advised(
            &request("09:00", "19:00", 1_000_000),
            &[
                stop("p001", "09:00", "10:00", 1),
                stop("p002", "11:00", "12:00", 1),
            ],
        );
        assert!(!rules(&found).contains(&"meal-missing"), "{found:?}");
    }

    #[test]
    fn a_late_start_an_early_end_and_a_long_stay_are_said() {
        // A morning without a meal, 40.000đ of 50.000đ: one café from 07:30 to 10:00.
        let found = advised(
            &request("06:00", "12:30", 50_000),
            &[stop("p004", "07:30", "10:00", 1)],
        );
        assert_eq!(rules(&found), ["idle-gap", "idle-gap", "long-stay"]);
        assert_eq!(
            found[0].message,
            "Lịch bắt đầu lúc 07:30, sau giờ bắt đầu chuyến đi 06:00 tới 90 phút."
        );
        assert_eq!(
            found[1].message,
            "Lịch kết thúc lúc 10:00, còn trống 150 phút tới giờ kết thúc chuyến đi 12:30."
        );
        assert_eq!(
            found[2].message,
            "Ở Điểm p004 150 phút, hơn gấp đôi thời gian thường ở đó (60 phút)."
        );
    }

    #[test]
    fn a_route_that_doubles_back_names_the_shorter_order() {
        // p001 and p004 are 2 minutes apart and p002 is 20 from both, but the schedule goes
        // p001, p002, p004: 40 minutes of rides where p001, p004, p002 takes 22.
        let draft = [
            stop("p001", "08:00", "09:00", 1),
            stop("p002", "10:00", "10:20", 1),
            stop("p004", "10:40", "11:30", 1),
        ];
        let trip = request("08:00", "11:30", 200_000);
        let found = advised_in(&data_with(20), &trip, &draft);
        assert_eq!(rules(&found), ["route-detour"]);
        assert_eq!(
            found[0].message,
            "Thứ tự hiện tại đi xe tổng 40 phút; thứ tự Điểm p001 → Điểm p004 → Điểm p002 chỉ 22 \
             phút, nếu giờ mở cửa và bữa ăn cho phép."
        );
        assert_eq!(found[0].place_id, None);

        // 20 minutes where 12 would do: 8 minutes more is not worth a change of route.
        assert_eq!(advised_in(&data_with(10), &trip, &draft), []);
    }

    #[test]
    fn a_detour_is_at_least_a_fifth_longer() {
        // Every ride takes 30 minutes but p001 → p002. The shortest order is 60 minutes.
        let rides = |first: i64| {
            data_of(move |from, to| match (from, to) {
                ("p001", "p002") => first,
                _ => 30,
            })
        };
        let draft = [
            stop("p001", "08:00", "09:00", 1),
            stop("p002", "10:00", "10:20", 1),
            stop("p004", "10:50", "11:30", 1),
        ];
        let trip = request("08:00", "11:30", 200_000);
        // 71 minutes: 11 more than 60, under a fifth.
        assert_eq!(advised_in(&rides(41), &trip, &draft), []);
        // 72 minutes: exactly a fifth more.
        assert_eq!(
            rules(&advised_in(&rides(42), &trip, &draft)),
            ["route-detour"]
        );
    }

    #[test]
    fn under_80_percent_of_the_budget_is_said_and_exactly_80_is_not() {
        let draft = [
            stop("p001", "08:00", "09:00", 1),
            stop("p004", "09:05", "10:00", 1),
        ];
        // 90.000đ spent.
        let found = advised(&request("08:00", "10:30", 200_000), &draft);
        assert_eq!(rules(&found), ["budget-underused"]);
        assert_eq!(
            found[0].message,
            "Mỗi người mới chi 90.000đ trên mức 200.000đ: còn chọn được món đặc trưng hơn hoặc \
             thêm điểm tham quan, vui chơi; không thêm bữa ăn chỉ để tiêu cho đủ."
        );
        // 80% of 112.500đ is 90.000đ.
        assert_eq!(advised(&request("08:00", "10:30", 112_500), &draft), []);
    }

    #[test]
    fn the_shortest_order_breaks_ties_by_the_earlier_node() {
        // A line 0 – 1 – 2: both directions cost 2; the one starting at node 0 wins.
        let line = |a: usize, b: usize| Some(a.abs_diff(b) as i64);
        assert_eq!(shortest_order(3, line), Some((vec![0, 1, 2], 2)));
        assert_eq!(shortest_order(1, line), Some((vec![0], 0)));
        assert_eq!(shortest_order(0, line), Some((Vec::new(), 0)));
        // An unknown ride, or more than 12 nodes: no order.
        assert_eq!(shortest_order(3, |a, b| (a + b != 3).then_some(1)), None);
        assert_eq!(shortest_order(13, line), None);
    }

    /// Every order of `0..n`.
    fn orders(n: usize) -> Vec<Vec<usize>> {
        if n == 0 {
            return vec![Vec::new()];
        }
        let mut out = Vec::new();
        for shorter in orders(n - 1) {
            for at in 0..=shorter.len() {
                let mut longer = shorter.clone();
                longer.insert(at, n - 1);
                out.push(longer);
            }
        }
        out
    }

    #[test]
    fn the_shortest_order_is_the_best_of_every_order() {
        // Seven nodes, rides that differ by direction: 5 040 orders to compare with.
        let ride = |a: usize, b: usize| ((a * 7 + b * 13 + a * b) % 23 + 3) as i64;
        for n in 2..=7 {
            let total = |order: &[usize]| -> i64 {
                order.windows(2).map(|pair| ride(pair[0], pair[1])).sum()
            };
            let best = orders(n)
                .into_iter()
                .min_by_key(|order| (total(order), order.clone()))
                .unwrap();
            let found = shortest_order(n, |a, b| Some(ride(a, b))).unwrap();
            assert_eq!(found, (best.clone(), total(&best)), "{n} nodes");
        }
    }

    #[test]
    fn a_place_serves_a_meal_only_when_open_half_an_hour_inside_it() {
        let [lunch, dinner] = MEALS;
        let day = (8 * 60, 21 * 60);
        assert!(lunch.in_trip(day) && dinner.in_trip(day));
        assert!(!dinner.in_trip((8 * 60, 19 * 60)));
        assert!(!lunch.in_trip((12 * 60, 21 * 60)));
        // Open 10:00–14:00: lunch, not dinner. Closing at 11:20 leaves 20 minutes of lunch.
        assert!(lunch.open_for(&[(600, 840)], day));
        assert!(!dinner.open_for(&[(600, 840)], day));
        assert!(!lunch.open_for(&[(480, 680)], day));
    }
}
