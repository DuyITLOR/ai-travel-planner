//! Domain types, request rules and response views of docs/contract/itineraries.md section 3.
//!
//! Only ids, times, quantities and notes are stored. Names, prices, travel times, costs and
//! violations are filled in by `agent::validator::check` each time a view is built, so the
//! client never supplies an amount and a saved itinerary always shows today's place data.

use std::collections::HashSet;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::agent::{
    model::{
        CostView, PLACE_IDS_MAX, PlaceData, QUANTITY_MAX, StopView, TripRequest, Violation,
        field_error, is_place_id, parse_conversation_id, parse_hhmm, parse_trip_request, utf16_len,
    },
    validator::{Checked, DraftItem, DraftStop, Rain, check_with, merge_items},
};

/// Section 3.2 `title`.
pub const TITLE_LEN_MAX: usize = 80;
/// Section 3.2 `origin`.
pub const ORIGIN_LEN_MAX: usize = 120;
/// Section 3.2 `stops[].note`.
pub const NOTE_LEN_MAX: usize = 200;
/// Section 3.2 `stops`: as many stops as the agent may schedule places.
pub const STOPS_MAX: usize = PLACE_IDS_MAX;
/// Section 3.2 `stops[].items`.
pub const ITEMS_MAX: usize = 20;
/// Section 3.2 `stops[].items[].itemId`.
pub const ITEM_ID_LEN_MAX: usize = 80;
/// Section 4.3: itineraries in one list.
pub const LIST_MAX: i64 = 50;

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
    pub origin: Option<String>,
    pub request: TripRequest,
    /// In time order (`start`, then `end`).
    pub stops: Vec<StoredStop>,
}

impl ItineraryInput {
    pub fn place_ids(&self) -> Vec<String> {
        place_ids(&self.stops)
    }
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

/// A saved itinerary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Itinerary {
    pub id: Uuid,
    pub input: ItineraryInput,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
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
    pub stop_count: i64,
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

/// Section 3.2 `stops`, sorted by time. `min` is 0 for a check and 1 for a save.
fn parse_stops(value: Option<&Value>, min: usize, errors: &mut Vec<Value>) -> Vec<StoredStop> {
    let list = match value.and_then(Value::as_array) {
        Some(list) if (min..=STOPS_MAX).contains(&list.len()) => list,
        _ => {
            errors.push(field_error(
                "/stops",
                &format!("must be an array of {min} to {STOPS_MAX} stops"),
            ));
            return Vec::new();
        }
    };
    let mut out = Vec::with_capacity(list.len());
    for (i, stop) in list.iter().enumerate() {
        let at = format!("/stops/{i}");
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

/// The body of `POST /itineraries/check` (section 4.1): `request` and `stops` only.
pub fn parse_check(obj: &Map<String, Value>) -> Result<(TripRequest, Vec<StoredStop>), Vec<Value>> {
    let mut errors = Vec::new();
    let request = match parse_trip_request(obj.get("request"), "/request") {
        Ok(r) => Some(r),
        Err(e) => {
            errors.extend(e);
            None
        }
    };
    let stops = parse_stops(obj.get("stops"), 0, &mut errors);
    match request {
        Some(request) if errors.is_empty() => Ok((request, stops)),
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

    let origin = optional_text(obj, "origin", "/origin", ORIGIN_LEN_MAX, &mut errors);

    let request = match parse_trip_request(obj.get("request"), "/request") {
        Ok(r) => Some(r),
        Err(e) => {
            errors.extend(e);
            None
        }
    };

    let stops = parse_stops(obj.get("stops"), 1, &mut errors);

    match (title, source, request) {
        (Some(title), Some(source), Some(request)) if errors.is_empty() => Ok(ItineraryInput {
            title,
            source,
            conversation_id,
            origin,
            request,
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

/// Section 3.3.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckView {
    pub stops: Vec<StopView>,
    pub cost: CostView,
    pub violations: Vec<Violation>,
    pub complete: bool,
}

impl CheckView {
    pub fn new(checked: Checked) -> Self {
        Self {
            complete: checked.violations.is_empty(),
            stops: checked.stops,
            cost: checked.cost,
            violations: checked.violations,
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

/// Section 3.1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItineraryView {
    pub id: Uuid,
    pub title: String,
    pub source: Source,
    pub conversation_id: Option<Uuid>,
    pub origin: Option<String>,
    pub request: TripRequest,
    pub stops: Vec<ItineraryStopView>,
    pub cost: CostView,
    pub violations: Vec<Violation>,
    pub complete: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl ItineraryView {
    /// Names, prices, travel times, costs and violations are computed here from `data`.
    pub fn new(itinerary: &Itinerary, data: &PlaceData, rain: Option<&Rain>) -> Self {
        let input = &itinerary.input;
        let checked = check_stops(&input.request, &input.stops, data, rain);
        // `check` keeps the time order and only drops stops whose place is gone, so each view
        // takes the note of the first stored stop it matches that is not taken yet.
        let mut taken = vec![false; input.stops.len()];
        let stops = checked
            .stops
            .into_iter()
            .map(|stop| {
                let found = input.stops.iter().enumerate().find(|(i, s)| {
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
            .collect();
        Self {
            id: itinerary.id,
            title: input.title.clone(),
            source: input.source,
            conversation_id: input.conversation_id,
            origin: input.origin.clone(),
            request: input.request.clone(),
            stops,
            cost: checked.cost,
            complete: checked.violations.is_empty(),
            violations: checked.violations,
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
    pub stop_count: i64,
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
                    stop_count: s.stop_count,
                    updated_at: timestamp(s.updated_at),
                })
                .collect(),
        }
    }
}
