//! The seven tools the model may call (docs/contract/agent.md section 4.4): their JSON schemas
//! and the code that answers them. `search_places`, `get_menu` and `get_travel_time` read the
//! data; `get_profile` and `get_weather` answer from the `Briefing` the server read when the
//! turn began; `compute_cost` and `validate_plan` are pure code over `agent::validator`. A bad
//! argument is answered with `{"error": ...}` for the model to read, never with an api error.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Value, json};

use super::{
    model::{
        PlaceData, QUANTITY_MAX, TripRequest, Violation, format_hhmm, is_place_id, parse_day,
        parse_hhmm, public_holiday_warning, weekday_key,
    },
    quality::{advise, shortest_order},
    store::{PlaceQuery, PlaceStore, StoreError},
    validator::{
        Checked, DraftItem, DraftStop, RAIN_LIMIT_PERCENT, Rain, check_with, merge_items, stop_cost,
    },
};
use crate::{
    plans::validator::clamp,
    posts::model::{Kind, Post},
    weather::{DayOutlook, HolidayView},
};

/// `rain-outdoor` looks at this many days from today (section 4.5).
pub const RAIN_RULE_DAYS: usize = 7;

/// `search_places` answers at most this many places.
pub const SEARCH_RESULTS_MAX: usize = 30;
const SEARCH_RESULTS_DEFAULT: usize = 15;
/// `search_places` `district`: a part of a district name, at most this many characters.
const DISTRICT_LEN_MAX: usize = 60;
/// A draft longer than this is not a one-day schedule.
pub const DRAFT_STOPS_MAX: usize = 24;
/// `placeIds` of `get_menu` and `get_travel_time`: as many as a schedule may choose (section 4.2).
pub const BATCH_IDS_MAX: usize = 12;

pub const CATEGORIES: [&str; 12] = [
    "museum",
    "landmark",
    "religious_site",
    "park_nature",
    "entertainment",
    "art_culture",
    "shopping_mall",
    "market",
    "street_food",
    "restaurant",
    "cafe",
    "nightlife",
];

pub const INTERESTS: [&str; 17] = [
    "history",
    "culture",
    "art",
    "architecture",
    "religion",
    "nature",
    "photography",
    "food",
    "street_food",
    "cafe",
    "nightlife",
    "shopping",
    "entertainment",
    "local_life",
    "family",
    "music",
    "view",
];

fn function(name: &str, description: &str, parameters: Value) -> Value {
    json!({
        "type": "function",
        "function": { "name": name, "description": description, "parameters": parameters },
    })
}

fn search_places_spec() -> Value {
    function(
        "search_places",
        "Tìm địa điểm ở TP.HCM trong dữ liệu (chỉ những điểm có giờ mở và có món/vé). \
         Lọc theo loại, quận, mức giá, sở thích, và đang mở trong một khoảng giờ của một ngày.",
        json!({
            "type": "object",
            "properties": {
                "category": { "type": "string", "enum": CATEGORIES },
                "district": { "type": "string", "description": "Một phần tên quận, vd \"Quận 1\"" },
                "maxPriceLevel": { "type": "integer", "minimum": 1, "maximum": 4,
                    "description": "1 < 50k, 2 = 50–150k, 3 = 150–400k, 4 > 400k mỗi người" },
                "interest": { "type": "string", "enum": INTERESTS },
                "day": { "type": "string", "description": "YYYY-MM-DD" },
                "openFrom": { "type": "string", "description": "HH:MM, cần đi kèm day" },
                "openUntil": { "type": "string", "description": "HH:MM, cần đi kèm day" },
                "limit": { "type": "integer", "minimum": 1, "maximum": SEARCH_RESULTS_MAX }
            }
        }),
    )
}

fn place_ids_schema(min: usize) -> Value {
    json!({
        "type": "array",
        "items": { "type": "string" },
        "minItems": min,
        "maxItems": BATCH_IDS_MAX
    })
}

fn get_menu_spec() -> Value {
    function(
        "get_menu",
        "Các món hoặc loại vé của một địa điểm (placeId) hoặc của nhiều địa điểm một lần \
         (placeIds), giá là số nguyên VND. Chỉ gửi một trong hai.",
        json!({
            "type": "object",
            "properties": {
                "placeId": { "type": "string", "description": "vd p001" },
                "placeIds": place_ids_schema(1)
            }
        }),
    )
}

fn get_travel_time_spec() -> Value {
    function(
        "get_travel_time",
        "Số phút đi xe máy từ địa điểm này tới địa điểm kia (fromPlaceId, toPlaceId), hoặc giữa \
         mọi cặp của placeIds trong một lần gọi. Với từ 3 placeIds còn trả shortestOrder: thứ tự \
         đi qua mọi điểm đó với tổng số phút ngắn nhất.",
        json!({
            "type": "object",
            "properties": {
                "fromPlaceId": { "type": "string" },
                "toPlaceId": { "type": "string" },
                "placeIds": place_ids_schema(2)
            }
        }),
    )
}

fn get_profile_spec() -> Value {
    function(
        "get_profile",
        "Hồ sơ du lịch của người đang lập lịch: các mã sở thích đã lưu và các địa điểm đã đi. \
         Dùng để chấm điểm hợp sở thích và tránh gợi ý lại nơi đã đi.",
        json!({ "type": "object", "properties": {} }),
    )
}

fn get_weather_spec() -> Value {
    function(
        "get_weather",
        "Dự báo của một ngày ở TP.HCM: khả năng mưa từng giờ (%), các giờ mưa trên 60% và ngày lễ. \
         Điểm ngoài trời không được xếp vào giờ mưa trên 60%.",
        json!({
            "type": "object",
            "properties": {
                "day": { "type": "string", "description": "YYYY-MM-DD, mặc định là ngày đi" }
            }
        }),
    )
}

fn items_schema() -> Value {
    json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "itemId": { "type": "string" },
                "quantity": { "type": "integer", "minimum": 1, "maximum": QUANTITY_MAX,
                    "description": "số phần mỗi người" }
            },
            "required": ["itemId", "quantity"]
        }
    })
}

fn compute_cost_spec() -> Value {
    function(
        "compute_cost",
        "Tính tiền mỗi người và cả nhóm theo giá trong dữ liệu. Đừng tự tính tiền.",
        json!({
            "type": "object",
            "properties": {
                "stops": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": { "placeId": { "type": "string" }, "items": items_schema() },
                        "required": ["placeId", "items"]
                    }
                }
            },
            "required": ["stops"]
        }),
    )
}

fn validate_plan_spec() -> Value {
    function(
        "validate_plan",
        "Kiểm tra một lịch: điểm và món có thật, trong khung giờ chuyến đi, trong giờ mở cửa, \
         không chồng giờ, đủ thời gian đi xe máy giữa hai điểm, điểm ngoài trời không rơi vào giờ \
         mưa trên 60%, không vượt mức mỗi người hay tổng của nhóm. Trả violations (lỗi, phải \
         sửa) và advice (chỗ chưa hợp lý nên sửa: thiếu bữa trưa hay tối, hai điểm ăn hay hai \
         quán cà phê dồn liền nhau, trống giờ, ở một điểm quá lâu, đi vòng, còn dư nhiều tiền).",
        json!({
            "type": "object",
            "properties": {
                "stops": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "placeId": { "type": "string" },
                            "start": { "type": "string", "description": "HH:MM" },
                            "end": { "type": "string", "description": "HH:MM" },
                            "items": items_schema()
                        },
                        "required": ["placeId", "start", "end", "items"]
                    }
                }
            },
            "required": ["stops"]
        }),
    )
}

/// Tools of `/agent/suggest`: finding places. Nothing there has a schedule to cost or check.
pub fn suggest_specs() -> Vec<Value> {
    vec![
        get_profile_spec(),
        search_places_spec(),
        get_menu_spec(),
        get_travel_time_spec(),
        get_weather_spec(),
    ]
}

/// Tools of `/agent/schedule`: the chosen places are known, so no search.
pub fn schedule_specs() -> Vec<Value> {
    vec![
        get_menu_spec(),
        get_travel_time_spec(),
        get_weather_spec(),
        compute_cost_spec(),
        validate_plan_spec(),
    ]
}

fn error(text: &str) -> Value {
    json!({ "error": text })
}

fn str_arg<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

// ---------- arguments (section 4.4: every one is checked) ----------

/// A tool's answer to arguments it cannot run with.
type ArgResult<T> = Result<T, Value>;

/// The arguments as an object whose keys are all in `allowed`; `at` names where they are
/// (`""` for the call itself, `stops[0]` for a stop).
fn only<'a>(
    args: &'a Value,
    allowed: &[&str],
    at: &str,
) -> ArgResult<&'a serde_json::Map<String, Value>> {
    let Some(obj) = args.as_object() else {
        return Err(error(&format!(
            "{} phải là một JSON object",
            at_or(at, "arguments")
        )));
    };
    if let Some(key) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        let known = if allowed.is_empty() {
            "tool này không nhận tham số nào".to_string()
        } else {
            format!("chỉ nhận {}", allowed.join(", "))
        };
        return Err(error(&format!(
            "không có tham số {}: {known}",
            at_key(at, key)
        )));
    }
    Ok(obj)
}

fn at_or<'a>(at: &'a str, otherwise: &'a str) -> &'a str {
    if at.is_empty() { otherwise } else { at }
}

fn at_key(at: &str, key: &str) -> String {
    if at.is_empty() {
        key.to_string()
    } else {
        format!("{at}.{key}")
    }
}

/// An optional string argument: absent or `null` is `None`; anything but a non-empty string
/// is an error.
fn opt_str<'a>(args: &'a Value, name: &str) -> ArgResult<Option<&'a str>> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if !s.is_empty() => Ok(Some(s)),
        Some(_) => Err(error(&format!("{name} phải là chuỗi khác rỗng"))),
    }
}

/// An optional integer argument in `min..=max`.
fn opt_int(args: &Value, name: &str, min: i64, max: i64) -> ArgResult<Option<i64>> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_i64()
            .filter(|n| (min..=max).contains(n))
            .map(Some)
            .ok_or_else(|| error(&format!("{name} phải là số nguyên {min}–{max}"))),
    }
}

/// An optional place id argument of the form p001.
fn opt_place<'a>(args: &'a Value, name: &str) -> ArgResult<Option<&'a str>> {
    match opt_str(args, name)? {
        Some(id) if !is_place_id(id) => Err(error(&format!("{name} phải có dạng p001"))),
        id => Ok(id),
    }
}

/// The `placeIds` of a batch call: `None` when absent or `null`, an error when it is not an
/// array of `min`–12 distinct ids of the form p001.
fn batch_ids(args: &Value, min: usize) -> ArgResult<Option<Vec<String>>> {
    let list = match args.get("placeIds") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(list)) => list,
        Some(_) => return Err(error("placeIds phải là mảng id dạng p001")),
    };
    if list.len() < min || list.len() > BATCH_IDS_MAX {
        return Err(error(&format!("placeIds cần {min}–{BATCH_IDS_MAX} id")));
    }
    let mut ids: Vec<String> = Vec::with_capacity(list.len());
    for id in list {
        match id.as_str().filter(|id| is_place_id(id)) {
            Some(id) if !ids.iter().any(|i| i == id) => ids.push(id.to_string()),
            Some(_) => return Err(error("placeIds không được trùng")),
            None => return Err(error("placeIds phải là mảng id dạng p001")),
        }
    }
    Ok(Some(ids))
}

/// What `get_menu` is asked for: one place or a batch, exactly one of the two.
enum MenuArgs {
    One(String),
    Many(Vec<String>),
}

fn menu_args(args: &Value) -> ArgResult<MenuArgs> {
    only(args, &["placeId", "placeIds"], "")?;
    match (opt_place(args, "placeId")?, batch_ids(args, 1)?) {
        (Some(id), None) => Ok(MenuArgs::One(id.to_string())),
        (None, Some(ids)) => Ok(MenuArgs::Many(ids)),
        (Some(_), Some(_)) => Err(error("chỉ gửi placeId hoặc placeIds, không cả hai")),
        (None, None) => Err(error("cần placeId hoặc placeIds")),
    }
}

/// What `get_travel_time` is asked for: one pair or every pair of a batch.
enum TravelArgs {
    Pair(String, String),
    Many(Vec<String>),
}

fn travel_args(args: &Value) -> ArgResult<TravelArgs> {
    only(args, &["fromPlaceId", "toPlaceId", "placeIds"], "")?;
    let from = opt_place(args, "fromPlaceId")?;
    let to = opt_place(args, "toPlaceId")?;
    match (from, to, batch_ids(args, 2)?) {
        (Some(f), Some(t), None) => Ok(TravelArgs::Pair(f.to_string(), t.to_string())),
        (None, None, Some(ids)) => Ok(TravelArgs::Many(ids)),
        (None, None, None) => Err(error("cần fromPlaceId và toPlaceId, hoặc placeIds")),
        (_, _, Some(_)) => Err(error(
            "chỉ gửi fromPlaceId và toPlaceId, hoặc placeIds, không cả hai",
        )),
        _ => Err(error("cần cả fromPlaceId và toPlaceId")),
    }
}

/// The shape of the `stops` of `compute_cost` (`with_times` false) and `validate_plan`: only
/// the keys of section 4.4, each of its type, at most 24 stops. Ids are checked by the tool.
fn check_stops(args: &Value, with_times: bool) -> ArgResult<()> {
    only(args, &["stops"], "")?;
    let list = match args.get("stops") {
        Some(Value::Array(list)) => list,
        None | Some(Value::Null) => return Err(error("thiếu mảng stops")),
        Some(_) => return Err(error("stops phải là mảng")),
    };
    if list.len() > DRAFT_STOPS_MAX {
        return Err(error(&format!("tối đa {DRAFT_STOPS_MAX} điểm")));
    }
    let stop_keys: &[&str] = if with_times {
        &["placeId", "start", "end", "items"]
    } else {
        &["placeId", "items"]
    };
    for (at, stop) in list.iter().enumerate() {
        let here = format!("stops[{at}]");
        only(stop, stop_keys, &here)?;
        if !matches!(opt_str(stop, "placeId"), Ok(Some(_))) {
            return Err(error(&format!("{here}.placeId phải là chuỗi khác rỗng")));
        }
        if with_times {
            for name in ["start", "end"] {
                if !stop.get(name).is_some_and(Value::is_string) {
                    return Err(error(&format!("{here}.{name} phải là chuỗi HH:MM")));
                }
            }
        }
        let items = match stop.get("items") {
            None | Some(Value::Null) => continue,
            Some(Value::Array(items)) => items,
            Some(_) => return Err(error(&format!("{here}.items phải là mảng"))),
        };
        for (j, item) in items.iter().enumerate() {
            let there = format!("{here}.items[{j}]");
            only(item, &["itemId", "quantity"], &there)?;
            if !matches!(opt_str(item, "itemId"), Ok(Some(_))) {
                return Err(error(&format!("{there}.itemId phải là chuỗi khác rỗng")));
            }
            opt_int(item, "quantity", 1, QUANTITY_MAX).map_err(|_| {
                error(&format!(
                    "{there}.quantity phải là số nguyên 1–{QUANTITY_MAX}"
                ))
            })?;
        }
    }
    Ok(())
}

/// Every ordered pair of `ids` the matrix knows, for a batch `get_travel_time`.
fn travel_pairs(ids: &[String], minutes: impl Fn(&str, &str) -> Option<i64>) -> Value {
    let mut out = Vec::new();
    for from in ids {
        for to in ids {
            if from != to
                && let Some(m) = minutes(from, to)
            {
                out.push(json!({ "fromPlaceId": from, "toPlaceId": to, "minutes": m }));
            }
        }
    }
    let mut answer = json!({ "minutes": out });
    // Section 4.4 `shortestOrder`: the order through every place with the fewest minutes.
    if ids.len() >= 3
        && let Some((order, _)) = shortest_order(ids.len(), |a, b| {
            minutes(ids.get(a)?.as_str(), ids.get(b)?.as_str())
        })
        && let Some(fields) = answer.as_object_mut()
    {
        let order: Vec<&String> = order.iter().filter_map(|&i| ids.get(i)).collect();
        fields.insert("shortestOrder".into(), json!(order));
    }
    answer
}

// ---------- briefing: the profile and the forecast, read once per turn ----------

/// What `get_profile` and `get_weather` answer from. The server reads both when the turn
/// begins (section 4.4), so no tool call waits on a database or an upstream.
#[derive(Debug, Clone, Default)]
pub struct Briefing {
    /// Interest codes of the caller's travel profile; `None` when it could not be read.
    /// Never a name, an email or a user id: only this reaches the model.
    pub interests: Option<Vec<String>>,
    /// The forecast days; empty when there is none to serve.
    pub weather: Vec<DayOutlook>,
    /// How many recent traveller posts name each place (`traveller_posts`); empty when the feed
    /// could not be read. Only place ids and counts, never a post's text or author.
    pub traveller_posts: BTreeMap<String, u32>,
    /// The public holiday on the trip day, from the holiday list whatever the forecast covers;
    /// `None` when there is none or it could not be read (section 4.5 "Ngày lễ").
    pub holiday: Option<HolidayView>,
}

/// At most this many of the newest posts are counted for the agent.
pub const TRAVELLER_POSTS_READ: u32 = 100;

/// Place id → how many of `posts` name it, for the agent's context. Promotional posts are
/// dropped here, before anything is counted: a business cannot make its own place look popular
/// to the agent (PA#4, session 6 slide 24). Only ids and counts leave this function; the text of
/// a post, written by a stranger, never reaches the model.
pub fn traveller_posts(posts: &[Post]) -> BTreeMap<String, u32> {
    let mut counts = BTreeMap::new();
    for post in posts.iter().filter(|p| p.kind != Kind::Promo) {
        if let Some(place) = post.place.as_ref().filter(|pl| is_place_id(&pl.id)) {
            *counts.entry(place.id.clone()).or_insert(0) += 1;
        }
    }
    counts
}

fn hour_label(hour: usize) -> String {
    format!("{hour:02}:00")
}

impl Briefing {
    fn outlook(&self, day: &str) -> Option<&DayOutlook> {
        let date = parse_day(day)?;
        self.weather.iter().find(|d| d.date == date)
    }

    /// The hourly rain of `day` for the `rain-outdoor` rule: only inside the 7-day forecast.
    pub fn rain(&self, day: &str) -> Option<Rain> {
        self.outlook(day)
            .filter(|d| d.days_ahead < RAIN_RULE_DAYS)
            .map(|d| Rain {
                by_hour: d.rain_by_hour,
            })
    }

    fn profile_json(&self, args: &Value) -> Value {
        if let Err(e) = only(args, &[], "") {
            return e;
        }
        match &self.interests {
            // No check-in feature yet: nothing is known as visited (section 4.4).
            Some(interests) => json!({ "interests": interests, "visitedPlaceIds": [] }),
            None => error("không đọc được hồ sơ; hãy dùng sở thích trong yêu cầu"),
        }
    }

    fn weather_json(&self, args: &Value, trip_day: Option<&str>) -> Value {
        let asked = match weather_day(args) {
            Ok(day) => day,
            Err(e) => return e,
        };
        let Some(day) = asked.or(trip_day) else {
            return error("thiếu day (YYYY-MM-DD)");
        };
        if parse_day(day).is_none() {
            return error("day phải là YYYY-MM-DD");
        }
        let Some(d) = self.outlook(day) else {
            return error("không có dự báo cho ngày này; luật mưa không áp dụng");
        };
        let rainy_hours: Vec<String> = d
            .rain_by_hour
            .iter()
            .enumerate()
            .filter(|(_, p)| **p > RAIN_LIMIT_PERCENT)
            .map(|(h, _)| hour_label(h))
            .collect();
        json!({
            "day": d.view.day,
            "summary": d.view.summary,
            "rainProbabilityMax": d.view.rain_probability_max,
            "rainPercentByHour": d.rain_by_hour,
            "rainyHours": rainy_hours,
            "rainRuleApplies": d.days_ahead < RAIN_RULE_DAYS,
            "holiday": d.view.holiday.as_ref().map(|h| h.name.clone()),
        })
    }

    /// The answer of a briefing tool, or `None` when `name` is another tool.
    pub fn answer(&self, name: &str, args: &Value, trip_day: Option<&str>) -> Option<Value> {
        match name {
            "get_profile" => Some(self.profile_json(args)),
            "get_weather" => Some(self.weather_json(args, trip_day)),
            _ => None,
        }
    }

    /// The hours an outdoor stop must avoid, as one Vietnamese line. No prompt carries it any
    /// more: rain reaches the model only through `get_weather` (section 4.9); it is kept for the
    /// test of the 7-day rain rule.
    pub fn rain_line(&self, day: &str) -> Option<String> {
        let rain = self.rain(day)?;
        let hours: Vec<String> = rain
            .by_hour
            .iter()
            .enumerate()
            .filter(|(_, p)| **p > RAIN_LIMIT_PERCENT)
            .map(|(h, _)| hour_label(h))
            .collect();
        Some(if hours.is_empty() {
            "không giờ nào mưa trên 60%".to_string()
        } else {
            format!("mưa trên 60% vào các giờ {}", hours.join(", "))
        })
    }
}

/// The `day` a `get_weather` call asks for: `None` when absent or `null`.
fn weather_day(args: &Value) -> ArgResult<Option<&str>> {
    only(args, &["day"], "")?;
    let day = opt_str(args, "day")?;
    if day.is_some_and(|d| parse_day(d).is_none()) {
        return Err(error("day phải là YYYY-MM-DD"));
    }
    Ok(day)
}

/// Section 4.4: the argument check of a `/agent/suggest` tool on its own, without running it,
/// so the loop checks a call before anything else: before the planner fills in the trip's day
/// or answers a repeated call from its cache. `Err` is the `{"error": ...}` the model reads.
pub fn check_suggest_args(name: &str, args: &Value) -> Result<(), Value> {
    match name {
        "search_places" => search_args(args).map(|_| ()),
        "get_menu" => menu_args(args).map(|_| ()),
        "get_travel_time" => travel_args(args).map(|_| ()),
        "get_profile" => only(args, &[], "").map(|_| ()),
        "get_weather" => weather_day(args).map(|_| ()),
        _ => Err(error("không có tool này")),
    }
}

// ---------- drafts ----------

fn parse_items(stop: &Value, at: usize) -> Result<Vec<DraftItem>, String> {
    let list = match stop.get("items") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(list)) => list,
        Some(_) => return Err(format!("stops[{at}].items phải là mảng")),
    };
    list.iter()
        .enumerate()
        .map(|(j, i)| {
            let item_id = str_arg(i, "itemId")
                .ok_or_else(|| format!("stops[{at}].items[{j}].itemId thiếu"))?
                .to_string();
            let quantity = match i.get("quantity") {
                None | Some(Value::Null) => 1,
                Some(q) => q
                    .as_i64()
                    .filter(|q| (1..=QUANTITY_MAX).contains(q))
                    .ok_or_else(|| {
                        format!("stops[{at}].items[{j}].quantity phải là số nguyên 1–20")
                    })?,
            };
            Ok(DraftItem { item_id, quantity })
        })
        .collect::<Result<Vec<_>, String>>()
        .map(merge_items)
}

/// The `stops` of a `validate_plan` call or of a final schedule answer. Price or name
/// fields the model adds are ignored: only ids, times and quantities are read.
pub fn parse_draft(value: &Value) -> Result<Vec<DraftStop>, String> {
    let list = value
        .get("stops")
        .and_then(Value::as_array)
        .ok_or("thiếu mảng stops")?;
    if list.len() > DRAFT_STOPS_MAX {
        return Err(format!("tối đa {DRAFT_STOPS_MAX} điểm"));
    }
    list.iter()
        .enumerate()
        .map(|(at, s)| {
            let place_id = str_arg(s, "placeId")
                .ok_or_else(|| format!("stops[{at}].placeId thiếu"))?
                .to_string();
            let time = |name: &str| {
                str_arg(s, name)
                    .and_then(parse_hhmm)
                    .ok_or_else(|| format!("stops[{at}].{name} phải là HH:MM từ 00:00 tới 23:59"))
            };
            Ok(DraftStop {
                place_id,
                start: time("start")?,
                end: time("end")?,
                items: parse_items(s, at)?,
            })
        })
        .collect()
}

/// What `validate_plan` answers: the same JSON the client would get, so the model sees
/// exactly what the server will report.
pub fn checked_json(checked: &Checked) -> Value {
    json!({
        "stops": checked.stops,
        "cost": checked.cost,
        "violations": checked.violations,
        "advice": checked.advice,
        "ok": checked.violations.is_empty(),
    })
}

// ---------- suggest: tools over the store ----------

fn place_json(p: &super::model::Place, day_key: Option<&str>) -> Value {
    let mut v = json!({
        "placeId": p.id,
        "name": p.name,
        "category": p.category,
        "district": p.district,
        "indoorOutdoor": p.indoor_outdoor,
        "priceLevel": p.price_level,
        "ticketPriceVnd": p.ticket_price_vnd.map(clamp),
        "typicalDurationMin": p.typical_duration_min,
        "interests": p.interests,
    });
    if let (Some(key), Some(obj)) = (day_key, v.as_object_mut()) {
        let hours: Vec<String> = p
            .ranges(key)
            .into_iter()
            .map(|(o, c)| format!("{}–{}", format_hhmm(o), format_hhmm(c)))
            .collect();
        obj.insert("hoursThatDay".into(), json!(hours));
    }
    v
}

/// A checked `search_places` call: the store query, the day, the opening window and the limit.
struct Search {
    query: PlaceQuery,
    day: Option<chrono::NaiveDate>,
    window: Option<(u32, u32)>,
    limit: usize,
}

fn search_args(args: &Value) -> ArgResult<Search> {
    only(
        args,
        &[
            "category",
            "district",
            "maxPriceLevel",
            "interest",
            "day",
            "openFrom",
            "openUntil",
            "limit",
        ],
        "",
    )?;
    let category = opt_str(args, "category")?;
    if category.is_some_and(|c| !CATEGORIES.contains(&c)) {
        return Err(error(&format!(
            "category phải là một trong: {}",
            CATEGORIES.join(", ")
        )));
    }
    let interest = opt_str(args, "interest")?;
    if interest.is_some_and(|i| !INTERESTS.contains(&i)) {
        return Err(error(&format!(
            "interest phải là một trong: {}",
            INTERESTS.join(", ")
        )));
    }
    let district = opt_str(args, "district")?;
    if district.is_some_and(|d| d.chars().count() > DISTRICT_LEN_MAX) {
        return Err(error(&format!("district tối đa {DISTRICT_LEN_MAX} ký tự")));
    }
    let max_price_level = opt_int(args, "maxPriceLevel", 1, 4)?;
    let limit = opt_int(args, "limit", 1, SEARCH_RESULTS_MAX as i64)?
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(SEARCH_RESULTS_DEFAULT);
    let day = match opt_str(args, "day")? {
        Some(d) => Some(parse_day(d).ok_or_else(|| error("day phải là YYYY-MM-DD"))?),
        None => None,
    };
    let time = |name: &str| -> ArgResult<Option<u32>> {
        match opt_str(args, name)? {
            Some(t) => parse_hhmm(t)
                .map(Some)
                .ok_or_else(|| error(&format!("{name} phải là HH:MM"))),
            None => Ok(None),
        }
    };
    let window = match (time("openFrom")?, time("openUntil")?) {
        (None, None) => None,
        (from, until) => {
            let (from, until) = (from.unwrap_or(0), until.unwrap_or(23 * 60 + 59));
            if day.is_none() {
                return Err(error("openFrom/openUntil cần đi kèm day"));
            }
            if until <= from {
                return Err(error("openUntil phải sau openFrom"));
            }
            Some((from, until))
        }
    };
    Ok(Search {
        query: PlaceQuery {
            category: category.map(str::to_string),
            district: district.map(str::to_string),
            max_price_level,
            interest: interest.map(str::to_string),
        },
        day,
        window,
        limit,
    })
}

async fn search_places(store: &dyn PlaceStore, args: &Value) -> Result<Value, StoreError> {
    let Search {
        query,
        day,
        window,
        limit,
    } = match search_args(args) {
        Ok(s) => s,
        Err(e) => return Ok(e),
    };
    let day_keys = day.map(|d| {
        use chrono::Datelike;
        (weekday_key(d.weekday()), weekday_key(d.weekday().pred()))
    });
    let places: Vec<Value> = store
        .search(query)
        .await?
        .into_iter()
        .filter(|p| p.has_hours())
        .filter(|p| match (day_keys, window) {
            (Some((today, yesterday)), Some((from, until))) => {
                super::validator::within_opening_hours(
                    &p.ranges(today),
                    &p.ranges(yesterday),
                    from,
                    until,
                )
            }
            (Some((today, _)), None) => !p.ranges(today).is_empty(),
            _ => true,
        })
        .take(limit)
        .map(|p| place_json(&p, day_keys.map(|(t, _)| t)))
        .collect();
    Ok(json!({ "count": places.len(), "places": places }))
}

async fn get_menu(store: &dyn PlaceStore, args: &Value) -> Result<Value, StoreError> {
    match menu_args(args) {
        Err(e) => Ok(e),
        Ok(MenuArgs::Many(ids)) => {
            let items = store.menus(&ids).await?;
            let menus: Vec<Value> = ids
                .iter()
                .map(|id| menu_json(id, items.iter().filter(|m| &m.place_id == id)))
                .collect();
            Ok(json!({ "menus": menus }))
        }
        Ok(MenuArgs::One(id)) => {
            let items = store.menus(std::slice::from_ref(&id)).await?;
            if items.is_empty() {
                return Ok(error("không có địa điểm này hoặc địa điểm không có món"));
            }
            Ok(menu_json(&id, items.iter()))
        }
    }
}

fn menu_json<'a>(id: &str, items: impl Iterator<Item = &'a super::model::MenuItem>) -> Value {
    let items: Vec<Value> = items
        .map(|m| {
            json!({ "itemId": m.item_id, "name": m.name, "kind": m.kind, "priceVnd": clamp(m.price_vnd) })
        })
        .collect();
    json!({ "placeId": id, "items": items })
}

async fn get_travel_time(store: &dyn PlaceStore, args: &Value) -> Result<Value, StoreError> {
    match travel_args(args) {
        Err(e) => Ok(e),
        Ok(TravelArgs::Many(ids)) => {
            let rows = store.travel_times(&ids).await?;
            Ok(travel_pairs(&ids, |a, b| {
                rows.iter()
                    .find(|t| t.from_place_id == a && t.to_place_id == b)
                    .map(|t| t.minutes)
            }))
        }
        Ok(TravelArgs::Pair(from, to)) => {
            if from == to {
                return Ok(json!({ "fromPlaceId": from, "toPlaceId": to, "minutes": 0 }));
            }
            let rows = store.travel_times(&[from.clone(), to.clone()]).await?;
            match rows
                .iter()
                .find(|t| t.from_place_id == from && t.to_place_id == to)
            {
                Some(t) => {
                    Ok(json!({ "fromPlaceId": from, "toPlaceId": to, "minutes": t.minutes }))
                }
                None => Ok(error("không có thời gian đi giữa hai địa điểm này")),
            }
        }
    }
}

/// Runs one tool of `/agent/suggest`: the briefing answers its two, the store the rest.
pub async fn run_suggest_tool_with(
    store: &dyn PlaceStore,
    briefing: &Briefing,
    trip_day: Option<&str>,
    name: &str,
    args: &Value,
) -> Result<Value, StoreError> {
    match briefing.answer(name, args, trip_day) {
        Some(answer) => Ok(answer),
        None => run_suggest_tool(store, name, args).await,
    }
}

/// Runs one data tool of `/agent/suggest`. A store failure ends the request (503 or 500).
pub async fn run_suggest_tool(
    store: &dyn PlaceStore,
    name: &str,
    args: &Value,
) -> Result<Value, StoreError> {
    match name {
        "search_places" => search_places(store, args).await,
        "get_menu" => get_menu(store, args).await,
        "get_travel_time" => get_travel_time(store, args).await,
        _ => Ok(error("không có tool này")),
    }
}

// ---------- schedule: tools over the loaded places ----------

/// What a schedule tool reads: the request and the chosen places' data, loaded once.
pub struct ScheduleContext<'a> {
    pub request: &'a TripRequest,
    pub allowed: &'a HashSet<String>,
    /// Section 4.2 `placeIds` in the request's order: `allowed` holds the same ids.
    pub chosen: &'a [String],
    /// Section 4.2 `pinnedIds`: each must be in the schedule (rule `pinned-missing`).
    pub pinned: &'a [String],
    pub data: &'a PlaceData,
    pub briefing: &'a Briefing,
}

/// A schedule tool's answer, and the checked draft when it was `validate_plan`.
pub struct ToolOutcome {
    pub result: Value,
    pub draft: Option<Checked>,
}

fn outcome(result: Value) -> ToolOutcome {
    ToolOutcome {
        result,
        draft: None,
    }
}

impl ScheduleContext<'_> {
    /// Ids that are all among the chosen places (section 4.2), or the error naming one that is not.
    fn all_chosen<'b>(&self, ids: &'b [String]) -> ArgResult<&'b [String]> {
        match ids.iter().find(|id| !self.allowed.contains(*id)) {
            Some(id) => Err(error(&format!("{id} không nằm trong các điểm đã chọn"))),
            None => Ok(ids),
        }
    }

    /// `get_menu` of one chosen place in a schedule turn: its items, and what the schedule
    /// needs to know of the place on the trip's day (section 4.4).
    fn place_menu(&self, id: &str) -> Value {
        let items = self.data.menus.get(id).map(|v| v.as_slice()).unwrap_or(&[]);
        let mut v = menu_json(id, items.iter());
        let (day_key, _) = self.request.weekday_keys().unwrap_or(("", ""));
        if let (Some(p), Some(obj)) = (self.data.places.get(id), v.as_object_mut()) {
            let hours: Vec<String> = p
                .ranges(day_key)
                .into_iter()
                .map(|(o, c)| format!("{}–{}", format_hhmm(o), format_hhmm(c)))
                .collect();
            obj.insert("name".into(), json!(p.name));
            // Section 4.4: the kind of place, so the model tells a place to eat from a café.
            obj.insert("category".into(), json!(p.category));
            obj.insert("indoorOutdoor".into(), json!(p.indoor_outdoor));
            obj.insert("hoursThatDay".into(), json!(hours));
            obj.insert("typicalDurationMin".into(), json!(p.typical_duration_min));
        }
        v
    }

    /// Section 4.5 "Món ở mỗi điểm": a stop of a chosen place that the model left with no item
    /// gets the place's cheapest item, quantity 1, so a schedule never holds a stop that Save
    /// refuses as `no-item`. The item comes from the data, as in the server's own schedule.
    fn with_an_item(&self, draft: &[DraftStop]) -> Vec<DraftStop> {
        draft
            .iter()
            .map(|s| {
                let mut s = s.clone();
                if s.items.is_empty()
                    && self.allowed.contains(&s.place_id)
                    && let Some(m) = self
                        .data
                        .menus
                        .get(&s.place_id)
                        .and_then(|menu| menu.iter().min_by_key(|m| m.price_vnd))
                {
                    s.items.push(DraftItem {
                        item_id: m.item_id.clone(),
                        quantity: 1,
                    });
                }
                s
            })
            .collect()
    }

    /// Section 4.5 on a draft, with the trip day's rain when the forecast covers it.
    pub fn check(&self, draft: &[DraftStop]) -> Checked {
        let rain = self.briefing.rain(&self.request.day);
        let draft = self.with_an_item(draft);
        let mut checked = check_with(self.request, &draft, self.allowed, self.data, rain.as_ref());
        // Last in `violations`, in the order of `pinnedIds` (section 4.5).
        for id in self.pinned {
            if checked.stops.iter().any(|s| &s.place_id == id) {
                continue;
            }
            let name = self
                .data
                .places
                .get(id)
                .map_or(id.as_str(), |p| p.name.as_str());
            checked.violations.push(Violation {
                rule: "pinned-missing",
                message: format!("{name} đã được ghim nhưng chưa có trong lịch."),
                place_id: Some(id.clone()),
                amount_vnd: None,
                limit_vnd: None,
            });
        }
        // Section 4.5 "Ngày đi hợp lý": advice on the kept stops, never a violation.
        checked.advice = advise(self.request, &checked, self.chosen, self.data);
        // Last in `ruleWarnings`, after the stops' (section 4.5 "Ngày lễ").
        if let Some(holiday) = &self.briefing.holiday {
            checked
                .warnings
                .push(public_holiday_warning(&self.request.day, &holiday.name));
        }
        checked
    }

    /// Section 4.10 "correct structure": the argument check of a schedule tool alone. An answer
    /// about missing data (no forecast for the day, no travel time between two places) is not an
    /// argument error, so the trace cannot read structure off `{"error"}` in the result.
    pub fn check_args(&self, name: &str, args: &Value) -> ArgResult<()> {
        match name {
            "get_weather" => match weather_day(args)? {
                Some(day) if parse_day(day).is_none() => Err(error("day phải là YYYY-MM-DD")),
                _ => Ok(()),
            },
            "get_menu" => match menu_args(args)? {
                MenuArgs::One(id) => self.all_chosen(std::slice::from_ref(&id)).map(|_| ()),
                MenuArgs::Many(ids) => self.all_chosen(&ids).map(|_| ()),
            },
            "get_travel_time" => match travel_args(args)? {
                TravelArgs::Many(ids) => self.all_chosen(&ids).map(|_| ()),
                TravelArgs::Pair(from, to) => self.all_chosen(&[from, to]).map(|_| ()),
            },
            // Every error `compute_cost` answers is about its arguments (shape, a place not
            // chosen, an item not of that place), so its answer is its check.
            "compute_cost" => {
                let answer = self.compute_cost(args);
                match answer.get("error") {
                    Some(_) => Err(answer),
                    None => Ok(()),
                }
            }
            "validate_plan" => check_stops(args, true)
                .and_then(|()| parse_draft(args).map(|_| ()).map_err(|e| error(&e))),
            _ => Err(error("không có tool này")),
        }
    }

    pub fn run(&self, name: &str, args: &Value) -> ToolOutcome {
        match name {
            // `get_profile` belongs to `/agent/suggest` only (section 4.4).
            "get_weather" => outcome(self.briefing.weather_json(args, Some(&self.request.day))),
            "get_menu" => outcome(match menu_args(args) {
                Err(e) => e,
                Ok(MenuArgs::One(id)) => match self.all_chosen(std::slice::from_ref(&id)) {
                    Ok(_) => self.place_menu(&id),
                    Err(e) => e,
                },
                Ok(MenuArgs::Many(ids)) => match self.all_chosen(&ids) {
                    Ok(ids) => {
                        json!({ "menus": ids.iter().map(|id| self.place_menu(id)).collect::<Vec<_>>() })
                    }
                    Err(e) => e,
                },
            }),
            "get_travel_time" => outcome(match travel_args(args) {
                Err(e) => e,
                Ok(TravelArgs::Many(ids)) => match self.all_chosen(&ids) {
                    Ok(ids) => travel_pairs(ids, |a, b| self.data.minutes(a, b)),
                    Err(e) => e,
                },
                Ok(TravelArgs::Pair(from, to)) => {
                    match self.all_chosen(&[from.clone(), to.clone()]) {
                        Err(e) => e,
                        Ok(_) => match self.data.minutes(&from, &to) {
                            Some(m) => {
                                json!({ "fromPlaceId": from, "toPlaceId": to, "minutes": m })
                            }
                            None => error("không có thời gian đi giữa hai địa điểm này"),
                        },
                    }
                }
            }),
            "compute_cost" => outcome(self.compute_cost(args)),
            "validate_plan" => match check_stops(args, true)
                .and_then(|_| parse_draft(args).map_err(|e| error(&e)))
            {
                Ok(draft) => {
                    let checked = self.check(&draft);
                    ToolOutcome {
                        result: checked_json(&checked),
                        draft: Some(checked),
                    }
                }
                Err(e) => outcome(e),
            },
            _ => outcome(error("không có tool này")),
        }
    }

    fn compute_cost(&self, args: &Value) -> Value {
        if let Err(e) = check_stops(args, false) {
            return e;
        }
        let list = args
            .get("stops")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        let mut per_stop = Vec::new();
        let mut per_person = 0i64;
        for (at, s) in list.iter().enumerate() {
            let place_id = s.get("placeId").and_then(Value::as_str).unwrap_or_default();
            if !self.allowed.contains(place_id) {
                return error(&format!(
                    "stops[{at}].placeId {place_id} không nằm trong các điểm đã chọn"
                ));
            }
            let items = match parse_items(s, at) {
                Ok(items) => items,
                Err(e) => return error(&e),
            };
            let mut views: Vec<super::model::ItemView> = Vec::with_capacity(items.len());
            for i in &items {
                let Some(m) = self.data.item(place_id, &i.item_id) else {
                    return error(&format!(
                        "stops[{at}]: món {} không thuộc {place_id}",
                        i.item_id
                    ));
                };
                views.push(super::model::ItemView {
                    item_id: m.item_id.clone(),
                    name: m.name.clone(),
                    unit_price_vnd: clamp(m.price_vnd),
                    quantity: i.quantity,
                });
            }
            let cost = stop_cost(&views);
            per_person = clamp(per_person.saturating_add(cost));
            per_stop.push(json!({ "placeId": place_id, "costPerPersonVnd": cost }));
        }
        json!({
            "stops": per_stop,
            "perPersonVnd": per_person,
            "people": self.request.people,
            "totalVnd": clamp(per_person.saturating_mul(self.request.people.max(0))),
            "budgetPerPersonVnd": clamp(self.request.per_person_limit()),
            "groupBudgetVnd": self.request.group_budget_vnd.map(clamp),
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::weather::{DayView, HolidayView};

    fn outlook(day: &str, days_ahead: usize, wet_hours: &[usize]) -> DayOutlook {
        let mut rain_by_hour = [10u8; 24];
        for h in wet_hours {
            rain_by_hour[*h] = 80;
        }
        DayOutlook {
            date: NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap(),
            days_ahead,
            view: DayView {
                day: day.into(),
                weather_code: 61,
                summary: "Mưa nhẹ",
                rain_probability_max: 80,
                precipitation_mm: 4.2,
                temp_max_c: Some(31.5),
                temp_min_c: Some(24.1),
                rainy: true,
                holiday: (days_ahead == 0).then(|| HolidayView {
                    name: "Ngày lễ thử".into(),
                    name_en: "Test holiday".into(),
                }),
            },
            rain_by_hour,
        }
    }

    fn briefing() -> Briefing {
        Briefing {
            interests: Some(vec!["history".into(), "cafe".into()]),
            weather: vec![
                outlook("2026-12-10", 0, &[13, 14]),
                outlook("2026-12-16", 6, &[]),
                outlook("2026-12-17", 7, &[9]),
            ],
            ..Briefing::default()
        }
    }

    fn names(specs: &[Value]) -> Vec<&str> {
        specs
            .iter()
            .filter_map(|s| s["function"]["name"].as_str())
            .collect()
    }

    /// Contract section 4.4: seven tools, each offered where the table says.
    #[test]
    fn the_seven_tools_are_offered_where_the_contract_says() {
        assert_eq!(
            names(&suggest_specs()),
            [
                "get_profile",
                "search_places",
                "get_menu",
                "get_travel_time",
                "get_weather"
            ]
        );
        assert_eq!(
            names(&schedule_specs()),
            [
                "get_menu",
                "get_travel_time",
                "get_weather",
                "compute_cost",
                "validate_plan"
            ]
        );
        let mut all: Vec<&str> = Vec::new();
        let (suggest, schedule) = (suggest_specs(), schedule_specs());
        all.extend(names(&suggest));
        all.extend(names(&schedule));
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 7);
    }

    #[test]
    fn get_profile_gives_interests_and_visited_places_and_nothing_about_the_person() {
        let answer = briefing().answer("get_profile", &json!({}), None).unwrap();
        assert_eq!(
            answer,
            json!({ "interests": ["history", "cafe"], "visitedPlaceIds": [] })
        );
        let unread = Briefing::default()
            .answer("get_profile", &json!({}), None)
            .unwrap();
        assert!(unread["error"].is_string());
    }

    #[test]
    fn get_weather_answers_for_the_day_asked_or_the_day_of_the_trip() {
        let b = briefing();
        let asked = b
            .answer("get_weather", &json!({ "day": "2026-12-10" }), None)
            .unwrap();
        assert_eq!(asked["rainyHours"], json!(["13:00", "14:00"]));
        assert_eq!(asked["rainPercentByHour"].as_array().unwrap().len(), 24);
        assert_eq!(asked["holiday"], json!("Ngày lễ thử"));
        assert_eq!(asked["rainRuleApplies"], json!(true));
        let trip = b
            .answer("get_weather", &json!({}), Some("2026-12-17"))
            .unwrap();
        assert_eq!(trip["rainyHours"], json!(["09:00"]));
        assert_eq!(trip["rainRuleApplies"], json!(false));
        assert_eq!(trip["holiday"], Value::Null);
    }

    #[test]
    fn get_weather_tells_the_model_when_it_has_nothing() {
        let b = briefing();
        for (args, day) in [
            (json!({}), None),
            (json!({ "day": "tomorrow" }), None),
            (json!({ "day": "2027-01-01" }), None),
        ] {
            let answer = b.answer("get_weather", &args, day).unwrap();
            assert!(answer["error"].is_string(), "{args}");
        }
        assert!(b.answer("search_places", &json!({}), None).is_none());
    }

    /// Section 4.5: the rain rule reads only the 7 days from today.
    #[test]
    fn the_rain_rule_reads_only_seven_days_of_forecast() {
        let b = briefing();
        assert_eq!(b.rain("2026-12-10").unwrap().by_hour[13], 80);
        assert!(b.rain("2026-12-16").is_some());
        assert!(b.rain("2026-12-17").is_none());
        assert!(b.rain("2026-12-25").is_none());
        assert!(Briefing::default().rain("2026-12-10").is_none());
        assert_eq!(
            b.rain_line("2026-12-10").unwrap(),
            "mưa trên 60% vào các giờ 13:00, 14:00"
        );
        assert_eq!(
            b.rain_line("2026-12-16").unwrap(),
            "không giờ nào mưa trên 60%"
        );
    }

    // ---------- section 4.4: every argument of every tool is checked ----------

    use crate::agent::{
        model::{MenuItem, Place, TravelTime, parse_trip_request},
        store::InMemoryPlaceStore,
    };

    const CHOSEN: [&str; 3] = ["p001", "p091", "p126"];

    fn data_file<T: serde::de::DeserializeOwned>(name: &str) -> T {
        let path = format!("{}/../../data/{name}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        serde_json::from_str(&text).unwrap()
    }

    fn travel() -> Vec<TravelTime> {
        let mut out = Vec::new();
        for from in CHOSEN {
            for to in CHOSEN {
                if from != to {
                    out.push(TravelTime {
                        from_place_id: from.into(),
                        to_place_id: to.into(),
                        minutes: 12,
                    });
                }
            }
        }
        out
    }

    fn store() -> InMemoryPlaceStore {
        InMemoryPlaceStore {
            places: data_file("places.json"),
            menu: data_file("menu_items.json"),
            travel: travel(),
            unavailable: false,
        }
    }

    fn request() -> TripRequest {
        parse_trip_request(
            Some(&json!({
                "day": "2026-12-10", "start": "09:00", "end": "21:00", "people": 4,
                "budgetPerPersonVnd": 500000
            })),
            "",
        )
        .unwrap()
    }

    /// Section 4.5 "Ngày lễ": the warning comes after the stops' and only on a holiday.
    #[test]
    fn a_holiday_on_the_trip_day_is_the_last_rule_warning() {
        let data = PlaceData::new(Vec::new(), Vec::new(), Vec::new());
        let allowed = HashSet::new();
        let request = request();
        let check = |briefing: &Briefing| {
            ScheduleContext {
                request: &request,
                allowed: &allowed,
                chosen: &[],
                pinned: &[],
                data: &data,
                briefing,
            }
            .check(&[])
        };

        let plain = check(&briefing());
        assert!(plain.warnings.iter().all(|w| w.rule != "public-holiday"));

        let holiday = Briefing {
            holiday: Some(HolidayView {
                name: "Tết Dương lịch".into(),
                name_en: "New Year's Day".into(),
            }),
            ..briefing()
        };
        let checked = check(&holiday);
        let last = checked.warnings.last().expect("a warning");
        assert_eq!(last.rule, "public-holiday");
        assert_eq!(
            last.message,
            "Ngày 10/12 là ngày lễ (Tết Dương lịch): nhiều nơi đông hơn, giờ mở có thể khác."
        );
        assert_eq!(last.place_id, None);
        assert!(checked.violations.is_empty(), "never a violation");
    }

    /// Runs `name` in a schedule turn over the three chosen places.
    fn scheduled(name: &str, args: &Value) -> Value {
        let places: Vec<Place> = data_file::<Vec<Place>>("places.json")
            .into_iter()
            .filter(|p| CHOSEN.contains(&p.id.as_str()))
            .collect();
        let menu: Vec<MenuItem> = data_file::<Vec<MenuItem>>("menu_items.json")
            .into_iter()
            .filter(|m| CHOSEN.contains(&m.place_id.as_str()))
            .collect();
        let data = PlaceData::new(places, menu, travel());
        let allowed: HashSet<String> = CHOSEN.iter().map(|s| s.to_string()).collect();
        let chosen: Vec<String> = CHOSEN.iter().map(|s| s.to_string()).collect();
        let request = request();
        let b = briefing();
        let ctx = ScheduleContext {
            request: &request,
            allowed: &allowed,
            chosen: &chosen,
            pinned: &[],
            data: &data,
            briefing: &b,
        };
        ctx.run(name, args).result
    }

    async fn suggested(name: &str, args: &Value) -> Value {
        run_suggest_tool_with(&store(), &briefing(), Some("2026-12-10"), name, args)
            .await
            .unwrap()
    }

    fn assert_error(answer: &Value, args: &Value) {
        assert!(answer["error"].is_string(), "{args} gave {answer}");
    }

    fn assert_ok(answer: &Value, args: &Value) {
        assert!(answer.get("error").is_none(), "{args} gave {answer}");
    }

    #[tokio::test]
    async fn get_profile_takes_no_argument() {
        assert_ok(&suggested("get_profile", &json!({})).await, &json!({}));
        for args in [
            json!({ "userId": "6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22" }),
            json!({ "member": "m1" }),
        ] {
            assert_error(&suggested("get_profile", &args).await, &args);
        }
    }

    #[tokio::test]
    async fn search_places_checks_every_argument() {
        for args in [
            json!({}),
            json!({ "category": "cafe", "interest": "history", "maxPriceLevel": 4, "limit": 30 }),
            json!({ "district": "Quận 1", "maxPriceLevel": 1, "limit": 1 }),
            json!({ "day": "2026-12-10", "openFrom": "09:00", "openUntil": "10:00" }),
            json!({ "category": null, "day": null }),
        ] {
            assert_ok(&suggested("search_places", &args).await, &args);
        }
        let long = "Q".repeat(61);
        for args in [
            json!({ "interest": "museum" }),
            json!({ "interest": 3 }),
            json!({ "maxPriceLevel": 0 }),
            json!({ "maxPriceLevel": 5 }),
            json!({ "maxPriceLevel": "2" }),
            json!({ "maxPriceLevel": 2.5 }),
            json!({ "district": 1 }),
            json!({ "district": "" }),
            json!({ "district": long }),
            json!({ "limit": "8" }),
            json!({ "limit": 0 }),
            json!({ "limit": 31 }),
            json!({ "category": 3 }),
            json!({ "category": "zoo" }),
            json!({ "day": 20261210 }),
            json!({ "openFrom": 9, "day": "2026-12-10" }),
            json!({ "near": "p001" }),
        ] {
            assert_error(&suggested("search_places", &args).await, &args);
        }
    }

    #[tokio::test]
    async fn get_menu_checks_every_argument() {
        for args in [
            json!({ "placeId": "p001" }),
            json!({ "placeIds": ["p001", "p091"] }),
        ] {
            assert_ok(&suggested("get_menu", &args).await, &args);
            assert_ok(&scheduled("get_menu", &args), &args);
        }
        let thirteen: Vec<String> = (1..=13).map(|i| format!("p{i:03}")).collect();
        for args in [
            json!({}),
            json!({ "placeId": 1 }),
            json!({ "placeId": "p001", "limit": 3 }),
            json!({ "placeId": "p001", "placeIds": ["p091"] }),
            json!({ "placeIds": [] }),
            json!({ "placeIds": thirteen }),
            json!({ "placeIds": ["p001", "p001"] }),
            json!({ "placeIds": "p001" }),
        ] {
            assert_error(&suggested("get_menu", &args).await, &args);
            assert_error(&scheduled("get_menu", &args), &args);
        }
        let other = json!({ "placeIds": ["p001", "p002"] });
        assert_error(&scheduled("get_menu", &other), &other);
    }

    #[tokio::test]
    async fn get_travel_time_checks_every_argument() {
        for args in [
            json!({ "fromPlaceId": "p001", "toPlaceId": "p091" }),
            json!({ "placeIds": ["p001", "p091", "p126"] }),
        ] {
            assert_ok(&suggested("get_travel_time", &args).await, &args);
            assert_ok(&scheduled("get_travel_time", &args), &args);
        }
        for args in [
            json!({ "fromPlaceId": "p001" }),
            json!({ "fromPlaceId": 1, "toPlaceId": "p091" }),
            json!({ "fromPlaceId": "p001", "toPlaceId": "p091", "mode": "car" }),
            json!({ "fromPlaceId": "p001", "toPlaceId": "p091", "placeIds": ["p001", "p091"] }),
            json!({ "placeIds": ["p001"] }),
            json!({ "placeIds": ["p001", 2] }),
        ] {
            assert_error(&suggested("get_travel_time", &args).await, &args);
            assert_error(&scheduled("get_travel_time", &args), &args);
        }
    }

    #[tokio::test]
    async fn get_weather_checks_every_argument() {
        for args in [
            json!({}),
            json!({ "day": "2026-12-10" }),
            json!({ "day": null }),
        ] {
            assert_ok(&suggested("get_weather", &args).await, &args);
            assert_ok(&scheduled("get_weather", &args), &args);
        }
        for args in [
            json!({ "day": 20261210 }),
            json!({ "day": "" }),
            json!({ "day": "2026-12-10", "hour": 9 }),
            json!({ "city": "Hà Nội" }),
        ] {
            assert_error(&suggested("get_weather", &args).await, &args);
            assert_error(&scheduled("get_weather", &args), &args);
        }
    }

    fn cost_stop() -> Value {
        json!({ "placeId": "p001", "items": [{ "itemId": "p001-m1", "quantity": 2 }] })
    }

    #[test]
    fn compute_cost_checks_every_argument() {
        let ok = json!({ "stops": [cost_stop()] });
        let answer = scheduled("compute_cost", &ok);
        assert_ok(&answer, &ok);
        assert_eq!(answer["perPersonVnd"], 120000);
        let many: Vec<Value> = (0..25).map(|_| cost_stop()).collect();
        for args in [
            json!({}),
            json!({ "stops": "p001" }),
            json!({ "stops": many }),
            json!({ "stops": [cost_stop()], "people": 2 }),
            json!({ "stops": [{ "placeId": "p001", "start": "09:00", "items": [] }] }),
            json!({ "stops": [{ "placeId": 1, "items": [] }] }),
            json!({ "stops": [{ "placeId": "p002", "items": [] }] }),
            json!({ "stops": [{ "placeId": "p001", "items": [{ "itemId": "p091-m1" }] }] }),
            json!({ "stops": [{ "placeId": "p001", "items": [{ "itemId": "p001-m1", "priceVnd": 1 }] }] }),
            json!({ "stops": [{ "placeId": "p001", "items": [{ "itemId": "p001-m1", "quantity": 21 }] }] }),
            json!({ "stops": [{ "placeId": "p001", "items": "p001-m1" }] }),
            json!({ "stops": ["p001"] }),
        ] {
            assert_error(&scheduled("compute_cost", &args), &args);
        }
    }

    #[test]
    fn validate_plan_checks_every_argument() {
        let stop = json!({ "placeId": "p001", "start": "09:00", "end": "10:00",
            "items": [{ "itemId": "p001-m1", "quantity": 1 }] });
        let ok = json!({ "stops": [stop] });
        assert_ok(&scheduled("validate_plan", &ok), &ok);
        // A place or an item outside the choice is a violation of section 4.5, not an error.
        let unknown = json!({ "stops": [{ "placeId": "p002", "start": "09:00", "end": "10:00",
            "items": [{ "itemId": "p091-m1", "quantity": 1 }] }] });
        let answer = scheduled("validate_plan", &unknown);
        assert_ok(&answer, &unknown);
        assert_eq!(answer["ok"], false);
        let many: Vec<Value> = (0..25).map(|_| stop.clone()).collect();
        for args in [
            json!({}),
            json!({ "stops": many }),
            json!({ "stops": [stop], "text": "Lịch đẹp" }),
            json!({ "stops": [{ "placeId": "p001", "start": "09:00", "end": "10:00", "items": [],
                "costPerPersonVnd": 1 }] }),
            json!({ "stops": [{ "placeId": "p001", "start": "09:00", "end": "10:00",
                "items": [{ "itemId": "p001-m1", "quantity": 1, "name": "Vé" }] }] }),
            json!({ "stops": [{ "placeId": "p001", "start": 9, "end": "10:00", "items": [] }] }),
            json!({ "stops": [{ "placeId": "p001", "start": "09:00", "end": "10:00", "items": [1] }] }),
        ] {
            assert_error(&scheduled("validate_plan", &args), &args);
        }
    }

    /// PA#4 (human gate): the agent has no tool that writes, shares or pays. Every tool it is
    /// offered reads the data or works out a figure, and any other name is an error in both turns.
    #[tokio::test]
    async fn no_tool_writes_shares_or_pays_and_any_other_name_is_an_error() {
        const READ_OR_COMPUTE: [&str; 7] = [
            "get_profile",
            "search_places",
            "get_menu",
            "get_travel_time",
            "get_weather",
            "compute_cost",
            "validate_plan",
        ];
        for spec in suggest_specs().iter().chain(schedule_specs().iter()) {
            let name = spec["function"]["name"].as_str().unwrap();
            assert!(READ_OR_COMPUTE.contains(&name), "{name} is offered");
        }
        for name in [
            "save_itinerary",
            "share_plan",
            "pay",
            "book_table",
            "send_email",
            "delete_itinerary",
            "update_trip",
            "set_cap",
        ] {
            let args = json!({ "tripId": "6f1c2f9e-4f7b-4c8e-9a51-0f8a2a3b1c22" });
            assert_error(&suggested(name, &args).await, &json!(name));
            assert_error(&scheduled(name, &args), &json!(name));
        }
    }
}
