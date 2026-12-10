//! The seven tools of the class brief with the names and arguments of eval/README.md
//! (*Tool-call log*), answered from the data folder. Every call is logged as it is made.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::{Value, json};

use super::{
    data::Dataset,
    request::{Request, Stop, date_str},
    rules::{self, Violation},
};
use crate::agent::model::{MenuItem, Place, parse_day};

/// At most this many tool calls in one run (eval `TOOL_LIMIT`).
pub const MAX_TOOL_CALLS: usize = 12;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub request_id: String,
    pub seq: usize,
    pub tool: &'static str,
    pub args: Value,
}

/// A place as `search_places` answers it: what ranking and scheduling need, cheapest item first.
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub id: String,
    pub name: String,
    pub category: String,
    pub district: String,
    pub setting: String,
    pub interests: Vec<String>,
    pub cheapest_vnd: i64,
}

pub struct Tools<'a> {
    pub data: &'a Dataset,
    pub req: &'a Request,
    pub log: Vec<LogLine>,
}

impl<'a> Tools<'a> {
    pub fn new(data: &'a Dataset, req: &'a Request) -> Self {
        Self {
            data,
            req,
            log: Vec::new(),
        }
    }

    pub fn calls(&self) -> usize {
        self.log.len()
    }

    pub fn left(&self) -> usize {
        MAX_TOOL_CALLS.saturating_sub(self.log.len())
    }

    fn record(&mut self, tool: &'static str, args: Value) {
        self.log.push(LogLine {
            request_id: self.req.id.clone(),
            seq: self.log.len() + 1,
            tool,
            args,
        });
    }

    /// The interest codes of one member. Members have ids, never names.
    pub fn get_profile(&mut self, member: &str) -> Vec<String> {
        self.record("get_profile", json!({ "member": member }));
        self.req.interests.get(member).cloned().unwrap_or_default()
    }

    /// Candidate places, open on `date` inside the requested hours when a date is given.
    pub fn search_places(&mut self, date: Option<&str>) -> Vec<Found> {
        let args = date.map_or_else(|| json!({}), |d| json!({ "date": d }));
        self.record("search_places", args);
        let day = date.and_then(parse_day);
        self.data
            .places
            .iter()
            .filter(|p| self.data.is_candidate(p))
            .filter(|p| {
                day.is_none_or(|d| {
                    self.data
                        .open_periods(p, d)
                        .iter()
                        .any(|&(o, c)| o < self.req.to && c > self.req.from)
                })
            })
            .map(|p| found(p, self.data.menu(&p.id)))
            .collect()
    }

    /// The menu of a place, cheapest first.
    pub fn get_menu(&mut self, place: &str) -> Vec<MenuItem> {
        self.record("get_menu", json!({ "place": place }));
        self.data.menu(place).to_vec()
    }

    pub fn get_travel_time(&mut self, from: &str, to: &str) -> Option<u32> {
        self.record("get_travel_time", json!({ "from": from, "to": to }));
        self.data.travel(from, to)
    }

    /// Hourly chance of rain of `date`, `None` when the data has no forecast for it.
    pub fn get_weather(&mut self, date: &str) -> Option<Vec<Option<u8>>> {
        self.record("get_weather", json!({ "date": date }));
        self.data.rain(date).map(<[Option<u8>]>::to_vec)
    }

    pub fn compute_cost(&mut self, stops: &[Stop]) -> std::collections::BTreeMap<String, i64> {
        self.record("compute_cost", json!({ "stops": stops }));
        rules::cost(stops, self.req, self.data)
    }

    pub fn validate_plan(&mut self, stops: &[Stop]) -> Vec<Violation> {
        self.record("validate_plan", json!({ "stops": stops }));
        rules::check(stops, self.req, self.data)
    }
}

fn found(p: &Place, menu: &[MenuItem]) -> Found {
    Found {
        id: p.id.clone(),
        name: p.name.clone(),
        category: p.category.clone(),
        district: p.district.clone(),
        setting: p.indoor_outdoor.clone(),
        interests: p.interests.clone(),
        cheapest_vnd: menu.first().map_or(0, |m| m.price_vnd),
    }
}

/// How many calls of each kind fit in the limit: `compute_cost` and `validate_plan` always,
/// then one weather call per date, one search per date (or one for all), one profile per member.
pub fn plan_calls(dates: usize, members: usize) -> (usize, bool, usize) {
    let fixed = 2;
    let weather = dates.min(MAX_TOOL_CALLS - fixed - 2);
    let per_date_search = fixed + weather + dates < MAX_TOOL_CALLS;
    let search = if per_date_search { dates } else { 1 };
    let profiles = members.min(MAX_TOOL_CALLS.saturating_sub(fixed + weather + search));
    (weather, per_date_search, profiles)
}

/// Rain by date as the planner reads it, from the weather calls made.
pub type RainByDate = HashMap<String, Vec<Option<u8>>>;

pub fn dates_of(req: &Request) -> Vec<String> {
    req.dates.iter().map(|d| date_str(*d)).collect()
}
