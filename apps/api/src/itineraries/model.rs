//! Domain types, request rules and response views of docs/contract/itineraries.md section 3.
//!
//! Only ids, times, quantities and notes are stored. Names, prices, travel times, costs and
//! violations are filled in by `agent::validator::check` each time a view is built, so the
//! client never supplies an amount and a saved itinerary always shows today's place data.

use std::collections::HashSet;

use chrono::{DateTime, Days, SecondsFormat, Utc};
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::agent::{
    model::{
        CostView, PLACE_IDS_MAX, PlaceData, QUANTITY_MAX, StopView, TripRequest, Violation,
        field_error, is_place_id, parse_conversation_id, parse_day, parse_hhmm, parse_trip_request,
        public_holiday_warning, utf16_len, vnd,
    },
    validator::{Checked, DraftItem, DraftStop, Rain, check_with, cost, merge_items},
};
use crate::plans::validator::{MAX_VND, clamp};
use crate::trips::model::Trip;
use crate::weather::HolidayView;

/// Section 3.2 `title`.
pub const TITLE_LEN_MAX: usize = 80;
/// Section 3.2 `origin`.
pub const ORIGIN_LEN_MAX: usize = 120;
/// Section 3.2 `stops[].note`.
pub const NOTE_LEN_MAX: usize = 200;
/// Section 3.2 `stops`: as many stops as the agent may schedule places.
pub const STOPS_MAX: usize = PLACE_IDS_MAX;
/// Section 3.2 `days`: a trip of one to seven days.
pub const DAYS_MAX: usize = 7;
/// Section 3.2 `stops[].items`.
pub const ITEMS_MAX: usize = 20;
/// Section 3.2 `stops[].items[].itemId`.
pub const ITEM_ID_LEN_MAX: usize = 80;
/// Section 4.3: itineraries in one list.
pub const LIST_MAX: i64 = 50;
/// Section 3.2 `version`: integers a JavaScript client reads exactly.
pub const VERSION_MAX: i64 = 9_007_199_254_740_991;
/// Section 3.2 `session.edits`.
pub const EDITS_MAX: i64 = 10_000;

/// Section 3.1 `source`: where the schedule came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Agent,
    Manual,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Manual => "manual",
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        match code {
            "agent" => Some(Self::Agent),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

/// One stop as it is stored: times in minutes since midnight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredStop {
    /// Which day of the trip, from 0 (section 3.2 `days`).
    pub day: usize,
    pub place_id: String,
    pub start: u32,
    pub end: u32,
    pub items: Vec<DraftItem>,
    pub note: Option<String>,
}

/// Section 3.2 after its rules passed; what a store writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItineraryInput {
    pub title: String,
    pub source: Source,
    pub conversation_id: Option<Uuid>,
    /// `days[].conversationId`, in order of day, each once: read for the pins on Save only
    /// (section 3.2 "Điểm đã ghim"), never stored.
    pub day_conversations: Vec<Uuid>,
    /// The group it is saved into (section 3.2 "Lưu vào nhóm").
    pub trip_id: Option<Uuid>,
    pub origin: Option<String>,
    pub request: TripRequest,
    /// 1 ..= `DAYS_MAX`; day `d` is `request.day` plus `d` days.
    pub day_count: usize,
    /// In order of day, then time (`start`, then `end`).
    pub stops: Vec<StoredStop>,
}

impl ItineraryInput {
    pub fn place_ids(&self) -> Vec<String> {
        place_ids(&self.stops)
    }

    /// `YYYY-MM-DD` of each day of the trip.
    pub fn dates(&self) -> Vec<String> {
        trip_dates(&self.request.day, self.day_count)
    }
}

/// `YYYY-MM-DD` of the `count` days starting at `first`. The rules guarantee `first` parses.
pub fn trip_dates(first: &str, count: usize) -> Vec<String> {
    let Some(start) = parse_day(first) else {
        return vec![first.to_string(); count];
    };
    (0..count)
        .map(|d| {
            u64::try_from(d)
                .ok()
                .and_then(|d| start.checked_add_days(Days::new(d)))
                .map_or_else(
                    || first.to_string(),
                    |day| day.format("%Y-%m-%d").to_string(),
                )
        })
        .collect()
}

/// The distinct place ids of `stops`, in first-seen order.
pub fn place_ids(stops: &[StoredStop]) -> Vec<String> {
    let mut seen = HashSet::new();
    stops
        .iter()
        .filter(|s| seen.insert(s.place_id.as_str()))
        .map(|s| s.place_id.clone())
        .collect()
}

/// Section 3.1 `updatedBy`: who saved an itinerary last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editor {
    pub user_id: Uuid,
    pub display_name: Option<String>,
}

/// A saved itinerary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Itinerary {
    pub id: Uuid,
    /// Who saved it: the only one who deletes it or moves it to another trip (sections 4.5, 4.6).
    pub author: Uuid,
    pub input: ItineraryInput,
    /// Section 3.1 `version`: 1 at creation, one more after each replace.
    pub version: i64,
    /// Section 3.1 `updatedBy`; `None` for a row no one saved since versions came.
    pub updated_by: Option<Editor>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Section 3.2 `session`: the planning session a save closes (section 4.8). `edits` is 0 in a
/// check, which ignores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionRef {
    pub id: Uuid,
    pub edits: i64,
}

/// Section 3.2 `session`: absent or `null` is none. `with_edits` is false for a check (section
/// 4.1), which reads only the id.
pub fn parse_session(
    obj: &Map<String, Value>,
    with_edits: bool,
) -> Result<Option<SessionRef>, Vec<Value>> {
    let session = match obj.get("session") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(session)) => session,
        Some(_) => {
            return Err(vec![field_error(
                "/session",
                "must be null or an object with id and edits",
            )]);
        }
    };
    let mut errors = Vec::new();
    let id = session
        .get("id")
        .and_then(Value::as_str)
        .and_then(parse_conversation_id);
    if id.is_none() {
        errors.push(field_error("/session/id", "must be a UUID"));
    }
    let edits = if with_edits {
        let edits = session
            .get("edits")
            .and_then(Value::as_i64)
            .filter(|n| (0..=EDITS_MAX).contains(n));
        if edits.is_none() {
            errors.push(field_error(
                "/session/edits",
                "must be an integer from 0 to 10000",
            ));
        }
        edits
    } else {
        Some(0)
    };
    match (id, edits) {
        (Some(id), Some(edits)) if errors.is_empty() => Ok(Some(SessionRef { id, edits })),
        _ => Err(errors),
    }
}

/// Section 3.2 `version` of a `PUT`: absent or `null` is none (no comparison).
pub fn parse_version(obj: &Map<String, Value>) -> Result<Option<i64>, Vec<Value>> {
    match obj.get("version") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_i64()
            .filter(|n| (1..=VERSION_MAX).contains(n))
            .map(Some)
            .ok_or_else(|| {
                vec![field_error(
                    "/version",
                    "must be null or an integer from 1 to 9007199254740991",
                )]
            }),
    }
}

/// The body without `session`: what an `Idempotency-Key` is compared against (section 4.2).
pub fn without_session(obj: &Map<String, Value>) -> Value {
    let mut body = obj.clone();
    body.remove("session");
    Value::Object(body)
}

/// Section 3.4, as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: Uuid,
    pub title: String,
    pub source: Source,
    pub day: String,
    pub start: String,
    pub end: String,
    pub people: i64,
    pub day_count: i64,
    pub stop_count: i64,
    pub trip_id: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
}

// ---------- request rules (section 3.2) ----------

/// A trimmed string of at most `max` UTF-16 units; absent, `null` or blank is `None`.
fn optional_text(
    obj: &Map<String, Value>,
    name: &str,
    pointer: &str,
    max: usize,
    errors: &mut Vec<Value>,
) -> Option<String> {
    match obj.get(name) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if utf16_len(s.trim()) <= max => {
            Some(s.trim().to_string()).filter(|s| !s.is_empty())
        }
        Some(_) => {
            errors.push(field_error(
                pointer,
                &format!("must be null or a string of at most {max} characters"),
            ));
            None
        }
    }
}

fn parse_items(value: Option<&Value>, at: &str, errors: &mut Vec<Value>) -> Vec<DraftItem> {
    let list = match value {
        None | Some(Value::Null) => return Vec::new(),
        Some(Value::Array(list)) if list.len() <= ITEMS_MAX => list,
        Some(_) => {
            errors.push(field_error(at, "must be an array of at most 20 items"));
            return Vec::new();
        }
    };
    let mut out = Vec::with_capacity(list.len());
    for (j, item) in list.iter().enumerate() {
        let id = item
            .get("itemId")
            .and_then(Value::as_str)
            .filter(|s| (1..=ITEM_ID_LEN_MAX).contains(&utf16_len(s)));
        if id.is_none() {
            errors.push(field_error(
                &format!("{at}/{j}/itemId"),
                "must be a string of 1 to 80 characters",
            ));
        }
        let quantity = item
            .get("quantity")
            .and_then(Value::as_i64)
            .filter(|q| (1..=QUANTITY_MAX).contains(q));
        if quantity.is_none() {
            errors.push(field_error(
                &format!("{at}/{j}/quantity"),
                "must be an integer from 1 to 20",
            ));
        }
        if let (Some(id), Some(quantity)) = (id, quantity) {
            out.push(DraftItem {
                item_id: id.to_string(),
                quantity,
            });
        }
    }
    merge_items(out)
}

/// The `stops` of one day at `base` (`/stops` or `/days/<d>/stops`), sorted by time. `min` is
/// 0 for a check and 1 for a save.
fn parse_stops(
    value: Option<&Value>,
    min: usize,
    base: &str,
    day: usize,
    errors: &mut Vec<Value>,
) -> Vec<StoredStop> {
    let list = match value.and_then(Value::as_array) {
        Some(list) if (min..=STOPS_MAX).contains(&list.len()) => list,
        _ => {
            errors.push(field_error(
                base,
                &format!("must be an array of {min} to {STOPS_MAX} stops"),
            ));
            return Vec::new();
        }
    };
    let mut out = Vec::with_capacity(list.len());
    for (i, stop) in list.iter().enumerate() {
        let at = format!("{base}/{i}");
        let Some(obj) = stop.as_object() else {
            errors.push(field_error(&at, "must be an object"));
            continue;
        };
        let place_id = obj
            .get("placeId")
            .and_then(Value::as_str)
            .filter(|s| is_place_id(s));
        if place_id.is_none() {
            errors.push(field_error(
                &format!("{at}/placeId"),
                "must be a place id: p and three digits",
            ));
        }
        let mut time = |name: &str| {
            let t = obj.get(name).and_then(Value::as_str).and_then(parse_hhmm);
            if t.is_none() {
                errors.push(field_error(
                    &format!("{at}/{name}"),
                    "must be HH:MM from 00:00 to 23:59",
                ));
            }
            t
        };
        let start = time("start");
        let end = time("end");
        if let (Some(s), Some(e)) = (start, end)
            && e <= s
        {
            errors.push(field_error(&format!("{at}/end"), "must be after start"));
        }
        let items = parse_items(obj.get("items"), &format!("{at}/items"), errors);
        let note = optional_text(obj, "note", &format!("{at}/note"), NOTE_LEN_MAX, errors);
        if let (Some(place_id), Some(start), Some(end)) = (place_id, start, end)
            && end > start
        {
            out.push(StoredStop {
                day,
                place_id: place_id.to_string(),
                start,
                end,
                items,
                note,
            });
        }
    }
    out.sort_by_key(|s| (s.start, s.end));
    out
}

/// Section 3.2 `days`, or `stops` as the one day when `days` is absent: the number of days and
/// every stop, in order of day and time.
fn parse_days(
    obj: &Map<String, Value>,
    min: usize,
    errors: &mut Vec<Value>,
) -> (usize, Vec<StoredStop>, Vec<Uuid>) {
    let days = match obj.get("days") {
        None | Some(Value::Null) => {
            return (
                1,
                parse_stops(obj.get("stops"), min, "/stops", 0, errors),
                Vec::new(),
            );
        }
        Some(Value::Array(days)) if (1..=DAYS_MAX).contains(&days.len()) => days,
        Some(_) => {
            errors.push(field_error(
                "/days",
                &format!("must be an array of 1 to {DAYS_MAX} days"),
            ));
            return (1, Vec::new(), Vec::new());
        }
    };
    let mut out = Vec::new();
    let mut conversations: Vec<Uuid> = Vec::new();
    for (d, day) in days.iter().enumerate() {
        let at = format!("/days/{d}");
        match day.as_object() {
            Some(day) => {
                match day.get("conversationId") {
                    None | Some(Value::Null) => {}
                    Some(v) => match v.as_str().and_then(parse_conversation_id) {
                        Some(id) if !conversations.contains(&id) => conversations.push(id),
                        Some(_) => {}
                        None => errors.push(field_error(
                            &format!("{at}/conversationId"),
                            "must be null or a UUID",
                        )),
                    },
                }
                out.extend(parse_stops(
                    day.get("stops"),
                    min,
                    &format!("{at}/stops"),
                    d,
                    errors,
                ));
            }
            None => errors.push(field_error(&at, "must be an object with stops")),
        }
    }
    (days.len(), out, conversations)
}

/// The body of `POST /itineraries/check` (section 4.1): `request` and `days` (or `stops`).
pub fn parse_check(
    obj: &Map<String, Value>,
) -> Result<(TripRequest, usize, Vec<StoredStop>), Vec<Value>> {
    let mut errors = Vec::new();
    let request = match parse_trip_request(obj.get("request"), "/request") {
        Ok(r) => Some(r),
        Err(e) => {
            errors.extend(e);
            None
        }
    };
    let (day_count, stops, _) = parse_days(obj, 0, &mut errors);
    match request {
        Some(request) if errors.is_empty() => Ok((request, day_count, stops)),
        _ => Err(errors),
    }
}

/// Section 3.2. Every broken field is reported, in the order of the table.
pub fn parse_itinerary(obj: &Map<String, Value>) -> Result<ItineraryInput, Vec<Value>> {
    let mut errors = Vec::new();

    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| (1..=TITLE_LEN_MAX).contains(&utf16_len(t)))
        .map(str::to_string);
    if title.is_none() {
        errors.push(field_error(
            "/title",
            "must be a string of 1 to 80 characters",
        ));
    }

    let source = match obj.get("source") {
        None | Some(Value::Null) => Some(Source::Manual),
        Some(v) => v.as_str().and_then(Source::parse),
    };
    if source.is_none() {
        errors.push(field_error("/source", "must be agent or manual"));
    }

    let conversation_id = match obj.get("conversationId") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let id = v.as_str().and_then(parse_conversation_id);
            if id.is_none() {
                errors.push(field_error("/conversationId", "must be null or a UUID"));
            }
            id
        }
    };

    let trip_id = match obj.get("tripId") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let id = v.as_str().and_then(parse_conversation_id);
            if id.is_none() {
                errors.push(field_error("/tripId", "must be null or a UUID"));
            }
            id
        }
    };

    let origin = optional_text(obj, "origin", "/origin", ORIGIN_LEN_MAX, &mut errors);

    let request = match parse_trip_request(obj.get("request"), "/request") {
        Ok(r) => Some(r),
        Err(e) => {
            errors.extend(e);
            None
        }
    };

    let (day_count, stops, day_conversations) = parse_days(obj, 1, &mut errors);

    match (title, source, request) {
        (Some(title), Some(source), Some(request)) if errors.is_empty() => Ok(ItineraryInput {
            title,
            source,
            conversation_id,
            day_conversations,
            trip_id,
            origin,
            request,
            day_count,
            stops,
        }),
        _ => Err(errors),
    }
}

// ---------- the rules (section 4, step 8) ----------

/// Runs the schedule rules of docs/contract/agent.md section 4.5 on `stops`. Every place of
/// the itinerary is allowed; one the data does not have comes back as `unknown-place`.
/// `rain` is the trip day's hourly rain when the 7-day forecast covers it (`rain-outdoor`).
pub fn check_stops(
    request: &TripRequest,
    stops: &[StoredStop],
    data: &PlaceData,
    rain: Option<&Rain>,
) -> Checked {
    let draft: Vec<DraftStop> = stops
        .iter()
        .map(|s| DraftStop {
            place_id: s.place_id.clone(),
            start: s.start,
            end: s.end,
            items: s.items.clone(),
        })
        .collect();
    let allowed: HashSet<String> = stops.iter().map(|s| s.place_id.clone()).collect();
    check_with(request, &draft, &allowed, data, rain)
}

/// A violation of section 3.1: the agent's Violation, with the day it belongs to on a trip of
/// more than one day. A one-day itinerary keeps the agent's shape exactly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TripViolation {
    #[serde(flatten)]
    pub violation: Violation,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<String>,
}

/// One day after the rules ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedDay {
    pub day: String,
    pub checked: Checked,
}

/// A whole trip after the rules ran (section 3.2 "Chuyến nhiều ngày").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedTrip {
    pub days: Vec<CheckedDay>,
    pub cost: CostView,
    pub violations: Vec<TripViolation>,
    /// Section 3.1 `warnings`: the days' RuleWarnings, tagged with their day like violations.
    pub warnings: Vec<TripViolation>,
}

/// `list` with `day` on each element (a trip of more than one day), or without.
fn on_day(list: &[Violation], day: Option<&str>) -> Vec<TripViolation> {
    list.iter()
        .cloned()
        .map(|violation| TripViolation {
            violation,
            day: day.map(str::to_string),
        })
        .collect()
}

/// Section 3.2 "Điểm đã ghim": a `pinned-missing` violation, without a day, for each id of
/// `pinned` that no stop holds, in the order of `pinned`. `data` names the place when it holds it.
pub fn pinned_missing(
    pinned: &[String],
    stops: &[StoredStop],
    data: &PlaceData,
) -> Vec<TripViolation> {
    pinned
        .iter()
        .filter(|id| !stops.iter().any(|s| &s.place_id == *id))
        .map(|id| {
            let name = data.places.get(id).map_or(id.as_str(), |p| p.name.as_str());
            TripViolation {
                violation: Violation {
                    rule: "pinned-missing",
                    message: format!("{name} đã được ghim nhưng chưa có trong lịch."),
                    place_id: Some(id.clone()),
                    amount_vnd: None,
                    limit_vnd: None,
                },
                day: None,
            }
        })
        .collect()
}

/// Section 3.2 "Món ở mỗi điểm": a `no-item` violation for each stop whose `items` is missing
/// or empty, in the order of the stops (day, then time), with the day on a trip of more than
/// one day. Only Save runs it, before `pinned-missing`.
pub fn no_item(
    request: &TripRequest,
    day_count: usize,
    stops: &[StoredStop],
    data: &PlaceData,
) -> Vec<TripViolation> {
    let dates = trip_dates(&request.day, day_count);
    let mut empty: Vec<&StoredStop> = stops.iter().filter(|s| s.items.is_empty()).collect();
    empty.sort_by_key(|s| (s.day, s.start, s.end));
    empty
        .into_iter()
        .map(|s| {
            let name = data
                .places
                .get(&s.place_id)
                .map_or(s.place_id.as_str(), |p| p.name.as_str());
            TripViolation {
                violation: Violation {
                    rule: "no-item",
                    message: format!(
                        "{name} chưa có món nào: chọn ít nhất một món (vé vào cửa cũng là một món)."
                    ),
                    place_id: Some(s.place_id.clone()),
                    amount_vnd: None,
                    limit_vnd: None,
                },
                day: (day_count > 1).then(|| dates.get(s.day).cloned()).flatten(),
            }
        })
        .collect()
}

/// Section 3.2 "Ngày lễ": the day's `public-holiday` warning goes after its stops' warnings.
fn with_holiday(checked: &mut Checked, day: &str, holiday: Option<&HolidayView>) {
    if let Some(h) = holiday {
        checked.warnings.push(public_holiday_warning(day, &h.name));
    }
}

/// The rules of section 3.2 on every day of a trip. `rains[d]` is day `d`'s hourly rain, when
/// the forecast covers it; `holidays[d]` the public holiday on day `d`, if any. One day runs the
/// agent's rules unchanged. More days run the rules day by day without a budget, then compare
/// the sum of all days with the trip's amounts.
pub fn check_trip(
    request: &TripRequest,
    day_count: usize,
    stops: &[StoredStop],
    data: &PlaceData,
    rains: &[Option<Rain>],
    holidays: &[Option<HolidayView>],
) -> CheckedTrip {
    let dates = trip_dates(&request.day, day_count);
    let rain = |d: usize| rains.get(d).copied().flatten();
    let holiday = |d: usize| holidays.get(d).and_then(Option::as_ref);
    if day_count <= 1 {
        let mut checked = check_stops(request, stops, data, rain(0).as_ref());
        with_holiday(&mut checked, &request.day, holiday(0));
        return CheckedTrip {
            cost: checked.cost.clone(),
            violations: on_day(&checked.violations, None),
            warnings: on_day(&checked.warnings, None),
            days: vec![CheckedDay {
                day: request.day.clone(),
                checked,
            }],
        };
    }

    let mut violations = Vec::new();
    let mut warnings = Vec::new();
    let mut days = Vec::with_capacity(day_count);
    for (d, date) in dates.into_iter().enumerate() {
        let one_day = TripRequest {
            day: date.clone(),
            budget_per_person_vnd: MAX_VND,
            group_budget_vnd: None,
            member_caps_vnd: Vec::new(),
            ..request.clone()
        };
        let todays: Vec<StoredStop> = stops.iter().filter(|s| s.day == d).cloned().collect();
        let mut checked = check_stops(&one_day, &todays, data, rain(d).as_ref());
        with_holiday(&mut checked, &date, holiday(d));
        // The day's cost against the trip's amounts, so `budgetPerPersonVnd` reads the same.
        checked.cost = cost(&checked.stops, request);
        violations.extend(on_day(&checked.violations, Some(&date)));
        warnings.extend(on_day(&checked.warnings, Some(&date)));
        days.push(CheckedDay { day: date, checked });
    }

    let per_person = clamp(days.iter().fold(0i64, |acc, d| {
        acc.saturating_add(d.checked.cost.per_person_vnd)
    }));
    let trip = CostView {
        per_person_vnd: per_person,
        people: request.people,
        total_vnd: clamp(per_person.saturating_mul(request.people.max(0))),
        budget_per_person_vnd: clamp(request.per_person_limit()),
        group_budget_vnd: request.group_budget_vnd.map(clamp),
    };
    let trip_violation = |violation| TripViolation {
        violation,
        day: None,
    };
    if trip.per_person_vnd > trip.budget_per_person_vnd {
        violations.push(trip_violation(Violation {
            rule: "over-budget",
            message: format!(
                "Cả chuyến {} ngày mỗi người chi {}, vượt mức {}{}.",
                day_count,
                vnd(trip.per_person_vnd),
                if trip.budget_per_person_vnd < request.budget_per_person_vnd {
                    "trần thấp nhất trong nhóm là "
                } else {
                    ""
                },
                vnd(trip.budget_per_person_vnd)
            ),
            place_id: None,
            amount_vnd: Some(trip.per_person_vnd),
            limit_vnd: Some(trip.budget_per_person_vnd),
        }));
    }
    if let Some(group) = trip.group_budget_vnd
        && trip.total_vnd > group
    {
        violations.push(trip_violation(Violation {
            rule: "over-group-budget",
            message: format!(
                "Cả chuyến {} ngày, nhóm {} người chi {}, vượt tổng của nhóm là {}.",
                day_count,
                trip.people,
                vnd(trip.total_vnd),
                vnd(group)
            ),
            place_id: None,
            amount_vnd: Some(trip.total_vnd),
            limit_vnd: Some(group),
        }));
    }
    CheckedTrip {
        days,
        cost: trip,
        violations,
        warnings,
    }
}

/// Section 3.2 "Lưu vào nhóm": the group's size, total and caps replace what the client sent,
/// so the lowest cap binds every member and the group's total holds. `budgetPerPersonVnd`
/// stays: it is this itinerary's own ceiling. Runs before the rules at save and at each read.
pub fn apply_trip(request: &mut TripRequest, trip: &Trip) {
    let TripLimits {
        people,
        group_budget_vnd,
        member_caps_vnd,
    } = TripLimits::of(trip);
    request.people = people;
    request.group_budget_vnd = Some(group_budget_vnd);
    request.member_caps_vnd = member_caps_vnd;
}

/// docs/contract/agent.md section 3 "Lượt có nhóm": an agent turn for a group takes the group's
/// size, and its total and caps as ceilings the request may only lower (a day's share of a longer
/// trip). The request's caps are amounts without user ids: they count only when their lowest is
/// below every cap of the group, and then as every member's cap.
pub fn tighten_to_trip(request: &mut TripRequest, trip: &Trip) {
    let asked_total = request.group_budget_vnd;
    let asked_cap = request.member_caps_vnd.iter().copied().min();
    apply_trip(request, trip);
    if let (Some(asked), Some(total)) = (asked_total, request.group_budget_vnd) {
        request.group_budget_vnd = Some(asked.min(total));
    }
    let lowest = request.member_caps_vnd.iter().copied().min();
    if let Some(cap) = asked_cap
        && lowest.is_none_or(|l| cap < l)
    {
        request.member_caps_vnd = vec![cap; trip.members.len()];
    }
}

/// What `apply_trip` writes into a request: the group's size, total and the caps its members set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TripLimits {
    pub people: i64,
    pub group_budget_vnd: i64,
    pub member_caps_vnd: Vec<i64>,
}

impl TripLimits {
    pub fn of(trip: &Trip) -> Self {
        Self {
            people: i64::try_from(trip.members.len()).unwrap_or(i64::MAX),
            group_budget_vnd: trip.budget_vnd,
            member_caps_vnd: trip.members.iter().filter_map(|m| m.cap_vnd).collect(),
        }
    }
}

/// Contract section 3.2: a saved itinerary keeps one amount, the per-person budget with the
/// member caps and the group total folded in. Call it only after the rules passed.
pub fn fold_budget(mut input: ItineraryInput) -> ItineraryInput {
    input.request.budget_per_person_vnd = input.request.folded_limit();
    input.request.group_budget_vnd = None;
    input.request.member_caps_vnd.clear();
    input
}

// ---------- views (section 3) ----------

fn timestamp(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Section 3.1 DayView; `S` is a Stop, with its `note` in an itinerary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DayView<S> {
    pub day: String,
    pub stops: Vec<S>,
    pub cost: CostView,
    pub violations: Vec<Violation>,
    /// The day's RuleWarnings, without `day` (section 3.1 DayView).
    pub warnings: Vec<Violation>,
}

/// Section 3.3.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckView {
    pub day_count: usize,
    pub days: Vec<DayView<StopView>>,
    pub stops: Vec<StopView>,
    pub cost: CostView,
    pub violations: Vec<TripViolation>,
    pub warnings: Vec<TripViolation>,
    pub complete: bool,
}

impl CheckView {
    pub fn new(trip: CheckedTrip) -> Self {
        let days: Vec<DayView<StopView>> = trip
            .days
            .into_iter()
            .map(|d| DayView {
                day: d.day,
                stops: d.checked.stops,
                cost: d.checked.cost,
                violations: d.checked.violations,
                warnings: d.checked.warnings,
            })
            .collect();
        Self {
            day_count: days.len(),
            stops: days.iter().flat_map(|d| d.stops.iter().cloned()).collect(),
            days,
            cost: trip.cost,
            complete: trip.violations.is_empty(),
            violations: trip.violations,
            warnings: trip.warnings,
        }
    }
}

/// A Stop of docs/contract/agent.md section 3 with the user's `note`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ItineraryStopView {
    #[serde(flatten)]
    pub stop: StopView,
    pub note: Option<String>,
}

/// The views of one day's checked stops, each with the note of the stored stop it came from.
/// `check` keeps the time order and only drops stops whose place is gone, so each view takes
/// the note of the first stored stop it matches that is not taken yet.
fn with_notes(checked: Vec<StopView>, stored: &[&StoredStop]) -> Vec<ItineraryStopView> {
    let mut taken = vec![false; stored.len()];
    checked
        .into_iter()
        .map(|stop| {
            let found = stored.iter().enumerate().find(|(i, s)| {
                !taken.get(*i).copied().unwrap_or(true)
                    && s.place_id == stop.place_id
                    && parse_hhmm(&stop.start) == Some(s.start)
                    && parse_hhmm(&stop.end) == Some(s.end)
            });
            let note = found.and_then(|(i, s)| {
                if let Some(slot) = taken.get_mut(i) {
                    *slot = true;
                }
                s.note.clone()
            });
            ItineraryStopView { stop, note }
        })
        .collect()
}

/// Section 3.1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItineraryView {
    pub id: Uuid,
    pub title: String,
    pub source: Source,
    pub conversation_id: Option<Uuid>,
    pub trip_id: Option<Uuid>,
    /// The caller saved it (section 3.1).
    pub mine: bool,
    /// The caller may replace it: the saver, or a member of its trip (section 4.5).
    pub can_edit: bool,
    pub version: i64,
    pub updated_by: Option<EditorView>,
    pub origin: Option<String>,
    pub request: TripRequest,
    pub day_count: usize,
    pub days: Vec<DayView<ItineraryStopView>>,
    pub stops: Vec<ItineraryStopView>,
    pub cost: CostView,
    pub violations: Vec<TripViolation>,
    /// Never blocks a save and never counts towards `complete` (section 3.1 `warnings`).
    pub warnings: Vec<TripViolation>,
    pub complete: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// Section 3.1 `updatedBy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorView {
    pub user_id: Uuid,
    pub display_name: Option<String>,
}

impl ItineraryView {
    /// Names, prices, travel times, costs and violations are computed here from `data`.
    /// `rains[d]` is day `d`'s hourly rain, when the forecast covers it, `holidays[d]` its public
    /// holiday. `viewer` is the caller, who could read it: the saver or a member of its trip.
    pub fn new(
        itinerary: &Itinerary,
        viewer: Uuid,
        data: &PlaceData,
        rains: &[Option<Rain>],
        holidays: &[Option<HolidayView>],
    ) -> Self {
        let input = &itinerary.input;
        let trip = check_trip(
            &input.request,
            input.day_count,
            &input.stops,
            data,
            rains,
            holidays,
        );
        let mine = itinerary.author == viewer;
        let days: Vec<DayView<ItineraryStopView>> = trip
            .days
            .into_iter()
            .enumerate()
            .map(|(d, day)| {
                let stored: Vec<&StoredStop> = input.stops.iter().filter(|s| s.day == d).collect();
                DayView {
                    day: day.day,
                    stops: with_notes(day.checked.stops, &stored),
                    cost: day.checked.cost,
                    violations: day.checked.violations,
                    warnings: day.checked.warnings,
                }
            })
            .collect();
        Self {
            id: itinerary.id,
            title: input.title.clone(),
            source: input.source,
            conversation_id: input.conversation_id,
            trip_id: input.trip_id,
            mine,
            can_edit: mine || input.trip_id.is_some(),
            version: itinerary.version,
            updated_by: itinerary.updated_by.as_ref().map(|e| EditorView {
                user_id: e.user_id,
                display_name: e.display_name.clone(),
            }),
            origin: input.origin.clone(),
            request: input.request.clone(),
            day_count: days.len(),
            stops: days.iter().flat_map(|d| d.stops.iter().cloned()).collect(),
            days,
            cost: trip.cost,
            complete: trip.violations.is_empty(),
            violations: trip.violations,
            warnings: trip.warnings,
            created_at: timestamp(itinerary.created_at),
            updated_at: timestamp(itinerary.updated_at),
        }
    }
}

/// Section 3.4.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryView {
    pub id: Uuid,
    pub title: String,
    pub source: Source,
    pub day: String,
    pub start: String,
    pub end: String,
    pub people: i64,
    pub day_count: i64,
    pub stop_count: i64,
    pub trip_id: Option<Uuid>,
    pub updated_at: String,
}

/// The `200` of section 4.3.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListView {
    pub itineraries: Vec<SummaryView>,
}

impl ListView {
    pub fn new(list: &[Summary]) -> Self {
        Self {
            itineraries: list
                .iter()
                .map(|s| SummaryView {
                    id: s.id,
                    title: s.title.clone(),
                    source: s.source,
                    day: s.day.clone(),
                    start: s.start.clone(),
                    end: s.end.clone(),
                    people: s.people,
                    day_count: s.day_count,
                    stop_count: s.stop_count,
                    trip_id: s.trip_id,
                    updated_at: timestamp(s.updated_at),
                })
                .collect(),
        }
    }
}
