//! The CLI's validator against the rules of eval/README.md, on small made-up data (never the
//! product owners' data, never a model): closing past midnight, rain, the lowest cap, the tool limit.

use std::collections::HashMap;

use atp_api::{
    agent::model::{MenuItem, Place},
    trip_eval::{
        data::Dataset,
        planner,
        request::{ItemChoice, Request, Stop},
        rules,
        tools::{self, MAX_TOOL_CALLS, Tools},
    },
};
use serde_json::json;

fn place(id: &str, setting: &str, hours: serde_json::Value) -> Place {
    serde_json::from_value(json!({
        "id": id, "name": id, "category": "park_nature", "district": "D1",
        "indoor_outdoor": setting, "ticket_price_vnd": 0, "price_level": 1,
        "typical_duration_min": 60, "opening_hours": hours, "interests": ["nature"]
    }))
    .unwrap()
}

fn every_day(open: &str, close: &str) -> serde_json::Value {
    let d = json!([[open, close]]);
    json!({ "mon": d, "tue": d, "wed": d, "thu": d, "fri": d, "sat": d, "sun": d })
}

fn item(id: &str, place: &str, price: i64) -> MenuItem {
    MenuItem {
        item_id: id.into(),
        place_id: place.into(),
        name: id.into(),
        kind: "food".into(),
        price_vnd: price,
    }
}

/// start, a park (outdoor) and a bar open Monday 19:00–26:00 only; 10 minutes between any two.
fn data(rain_at_13: u8) -> Dataset {
    let bar_hours = json!({ "mon": [["19:00", "26:00"]], "tue": [], "wed": [], "thu": [], "fri": [], "sat": [], "sun": [] });
    let places = vec![
        place("start", "indoor", every_day("00:00", "24:00")),
        place("park", "outdoor", every_day("06:00", "22:00")),
        place("bar", "indoor", bar_hours),
    ];
    let menu = vec![
        item("start-1", "start", 0),
        item("park-1", "park", 0),
        item("park-2", "park", 120_000),
        item("bar-1", "bar", 50_000),
    ];
    let nodes = vec!["start".to_string(), "park".into(), "bar".into()];
    let minutes = vec![
        vec![Some(0), Some(10), Some(10)],
        vec![Some(10), Some(0), Some(10)],
        vec![Some(10), Some(10), Some(0)],
    ];
    let mut rain = vec![Some(10u8); 24];
    rain[13] = Some(rain_at_13);
    let weather = HashMap::from([("2026-12-15".to_string(), rain)]);
    Dataset::new(places, menu, nodes, minutes, weather)
}

fn request(dates: &str, budget: serde_json::Value) -> Request {
    Request::parse(
        &json!({
            "id": "t1", "asOf": "2026-12-14", "dates": serde_json::from_str::<serde_json::Value>(dates).unwrap(),
            "hours": { "from": "00:00", "to": "23:00" }, "startingPoint": "start",
            "budget": budget, "interests": { "me": ["nature"] }
        })
        .to_string(),
    )
    .unwrap()
}

fn me(amount: i64) -> serde_json::Value {
    json!({ "kind": "individual", "amount": amount })
}

fn stop(date: &str, place: &str, start: &str, end: &str, item: &str) -> Stop {
    Stop {
        date: date.into(),
        place: place.into(),
        start: start.into(),
        end: end.into(),
        items: vec![ItemChoice { item: item.into() }],
    }
}

fn rules_of(stops: &[Stop], req: &Request, d: &Dataset) -> Vec<&'static str> {
    rules::check(stops, req, d)
        .into_iter()
        .map(|v| v.rule)
        .collect()
}

#[test]
fn a_closing_past_midnight_opens_the_next_morning_until_that_hour() {
    let d = data(10);
    let req = request(r#"["2026-12-14","2026-12-15"]"#, me(500_000));
    let monday = stop("2026-12-14", "bar", "19:00", "20:00", "bar-1");
    let ok = [
        monday.clone(),
        stop("2026-12-15", "bar", "01:00", "02:00", "bar-1"),
    ];
    assert_eq!(rules_of(&ok, &req, &d), Vec::<&str>::new());
    let late = [monday, stop("2026-12-15", "bar", "01:30", "02:30", "bar-1")];
    assert_eq!(rules_of(&late, &req, &d), vec!["CLOSED"]);
}

#[test]
fn rain_above_60_refuses_an_outdoor_stop_that_touches_the_hour() {
    let req = request(r#"["2026-12-15"]"#, me(500_000));
    let before = [stop("2026-12-15", "park", "12:00", "13:00", "park-1")];
    let touching = [stop("2026-12-15", "park", "12:30", "13:30", "park-1")];
    assert_eq!(rules_of(&before, &req, &data(61)), Vec::<&str>::new());
    assert_eq!(rules_of(&touching, &req, &data(61)), vec!["RAIN"]);
    assert_eq!(rules_of(&touching, &req, &data(60)), Vec::<&str>::new());
}

#[test]
fn rain_does_not_apply_past_the_forecast_window() {
    let d = data(90);
    let mut req = request(r#"["2026-12-15"]"#, me(500_000));
    req.as_of = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let touching = [stop("2026-12-15", "park", "12:30", "13:30", "park-1")];
    assert_eq!(rules_of(&touching, &req, &d), Vec::<&str>::new());
}

#[test]
fn the_lowest_cap_binds_every_member_and_the_total_binds_the_group() {
    let d = data(10);
    let group = json!({ "kind": "group", "total": 300_000, "members": [{ "id": "m1", "cap": 100_000 }, { "id": "m2" }] });
    let req = request(r#"["2026-12-15"]"#, group);
    let plan = [stop("2026-12-15", "park", "09:00", "10:00", "park-2")];
    assert_eq!(rules_of(&plan, &req, &d), vec!["OVER_CAP"]);
    assert_eq!(rules::cost(&plan, &req, &d).get("m2"), Some(&120_000));
    assert_eq!(req.per_member_limit(), 100_000);
}

#[test]
fn the_plan_limit_is_the_lowest_cap_when_the_caps_differ() {
    // PR #73: planning to the highest cap put the member with the lowest one over it.
    let group = json!({ "kind": "group", "total": 1_500_000, "members": [
        { "id": "m1", "cap": 100_000 }, { "id": "m2", "cap": 600_000 }, { "id": "m3" }
    ] });
    let req = request(r#"["2026-12-15"]"#, group);
    assert_eq!(req.per_member_limit(), 100_000);
}

#[test]
fn a_member_with_nothing_chosen_and_an_empty_day_fail() {
    let d = data(10);
    let req = request(r#"["2026-12-14","2026-12-15"]"#, me(500_000));
    let mut s = stop("2026-12-15", "park", "09:00", "10:00", "park-1");
    s.items.clear();
    assert_eq!(rules_of(&[s], &req, &d), vec!["NO_ITEM", "EMPTY_DAY"]);
}

#[test]
fn the_planner_keeps_an_outdoor_stop_out_of_a_rainy_hour() {
    let d = data(95);
    let req = request(r#"["2026-12-15"]"#, me(0));
    let mut t = Tools::new(&d, &req);
    let rain = HashMap::from([(
        "2026-12-15".to_string(),
        t.get_weather("2026-12-15").unwrap(),
    )]);
    let found = t.search_places(Some("2026-12-15"));
    let mut late = req.clone();
    late.from = 12 * 60 + 30;
    let stops = planner::schedule(&d, &late, &found, &rain);
    assert!(!stops.is_empty());
    assert!(
        stops
            .iter()
            .all(|s| s.place != "park" || s.start.as_str() >= "14:00"),
        "{stops:?}"
    );
    assert_eq!(rules::check(&stops, &late, &d), vec![]);
}

#[test]
fn the_calls_planned_never_pass_the_limit() {
    for dates in 1..=8 {
        for members in 1..=10 {
            let (weather, per_date, profiles) = tools::plan_calls(dates, members);
            let search = if per_date { dates } else { 1 };
            let total = 2 + weather + search + profiles;
            assert!(
                total <= MAX_TOOL_CALLS,
                "{dates} dates, {members} members: {total} calls"
            );
            assert!(
                profiles >= 1,
                "{dates} dates, {members} members: no profile call"
            );
        }
    }
}
