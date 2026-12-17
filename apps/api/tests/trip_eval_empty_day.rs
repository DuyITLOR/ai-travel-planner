//! The CLI's scheduler on the product owners' `data/` (read only) with no model: a five-day trip
//! with only an evening window has few places open, and the greedy day-by-day scheduler spent them
//! all on the first days, leaving a date with no stop (eval rule EMPTY_DAY). Requests from a
//! grader's 432-request set, where 3 plans failed this way.

use std::path::Path;

use atp_api::trip_eval::{
    self,
    data::Dataset,
    request::{Request, date_str},
    rules,
};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

const EVENING_TRIPS: [&str; 4] = [
    r#"{"id": "n5-0369", "asOf": "2026-12-14", "dates": ["2026-12-21", "2026-12-22", "2026-12-23", "2026-12-24", "2026-12-25"], "hours": {"from": "17:00", "to": "23:30"}, "startingPoint": "p094", "budget": {"kind": "individual", "amount": 700000}, "interests": {"me": ["art", "history"]}}"#,
    r#"{"id": "n5-0371", "asOf": "2026-12-14", "dates": ["2026-12-19", "2026-12-20", "2026-12-21", "2026-12-22", "2026-12-23"], "hours": {"from": "17:00", "to": "23:30"}, "startingPoint": "p059", "budget": {"kind": "individual", "amount": 300000}, "interests": {"me": ["history", "art"]}}"#,
    r#"{"id": "n5-0408", "asOf": "2026-12-14", "dates": ["2026-12-20", "2026-12-21", "2026-12-22", "2026-12-23", "2026-12-24"], "hours": {"from": "19:00", "to": "23:00"}, "startingPoint": "p097", "budget": {"kind": "group", "total": 1600000, "members": [{"id": "m1", "cap": 250000}, {"id": "m2", "cap": 100000}, {"id": "m3"}, {"id": "m4"}, {"id": "m5", "cap": 100000}]}, "interests": {"m1": ["history"], "m2": ["nature"], "m3": ["art"], "m4": ["shopping"], "m5": ["nightlife"]}}"#,
    r#"{"id": "evening-5", "asOf": "2026-12-14", "dates": ["2026-12-22", "2026-12-23", "2026-12-24", "2026-12-25", "2026-12-26"], "hours": {"from": "17:00", "to": "23:00"}, "startingPoint": "p094", "budget": {"kind": "individual", "amount": 100000}, "interests": {"me": ["history", "art"]}}"#,
];

#[tokio::test]
async fn a_five_day_evening_trip_has_a_stop_on_every_date() {
    let data = Dataset::load(Path::new(&format!("{ROOT}/data"))).expect("data/ loads");
    let mut problems = Vec::new();
    for line in EVENING_TRIPS {
        let req = Request::parse(line).unwrap();
        let out = trip_eval::run(&data, &req, None).await;
        for date in &req.dates {
            let day = date_str(*date);
            if !out.plan.stops.iter().any(|s| s.date == day) {
                problems.push(format!("{}: no stop on {day}", req.id));
            }
        }
        // The CLI's own validate_plan, then the rules again from the stops alone.
        for v in out
            .violations
            .iter()
            .chain(&rules::check(&out.plan.stops, &req, &data))
        {
            problems.push(format!("{}: {} {}", req.id, v.rule, v.message));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
