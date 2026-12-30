//! Shapes of docs/contract/agent.md section 3, the request rules of sections 4.1 and 4.2, the
//! views of sections 4.1 and 4.2 (`202`), 4.6 and 4.7, and the `selection` text of section 4.7.
//! The Zod mirror is `packages/shared/src/agent.ts`.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Datelike, NaiveDate, SecondsFormat, Utc, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::conversations::{Conversation, ConversationSummary, MessageKind, Role, StoredMessage};
use crate::plans::validator::MAX_VND;

/// Section 3: `people` is 1 to 20.
pub const PEOPLE_MAX: i64 = 20;
/// Section 3: at most 10 interests of 1 to 40 characters (UTF-16 code units, `utf16_len`).
pub const INTERESTS_MAX: usize = 10;
pub const INTEREST_LEN_MAX: usize = 40;
/// Section 4.1: 1 to 20 messages of 1 to 2000 characters.
pub const MESSAGES_MAX: usize = 20;
pub const MESSAGE_LEN_MAX: usize = 2000;
/// Section 4.1 `answers`: 1 to 4 pairs, each string 1 to 2000 characters.
pub const ANSWERS_MAX: usize = 4;
/// Section 4.2: 1 to 12 place ids; `pinnedIds` and `droppedIds` hold at most as many.
pub const PLACE_IDS_MAX: usize = 12;
/// Section 4.7 `selection` text: at most 5 names, each cut to 60 characters.
pub const SELECTION_NAMES_MAX: usize = 5;
pub const SELECTION_NAME_LEN_MAX: usize = 60;
/// Section 3: at most 12 candidates, a reason of at most 300 characters (UTF-16 code units).
pub const CANDIDATES_MAX: usize = 12;
/// Section 4.1: the fewest candidates of a trip of up to 8 hours; a longer trip is offered one
/// more per hour up to `CANDIDATES_MAX`. Fewer picks are topped up by the server when the data
/// has the places.
pub const CANDIDATES_MIN: usize = 8;
/// Section 4.1: the `reason` of a place the server added.
pub const ADDED_REASON: &str = "Server thêm cho đủ điểm: mở cửa ngày đi và có món trong dữ liệu.";
pub const REASON_LEN_MAX: usize = 300;
/// Section 3: `items[].quantity` is 1 to 20 per person.
pub const QUANTITY_MAX: i64 = 20;
/// Section 4.1: a `question` reply carries at most 4 Questions.
pub const QUESTIONS_MAX: usize = 4;
/// Section 3 Question: at most 6 options; a text of 1 to 120 and an option of 1 to 40
/// characters (UTF-16 code units). Same as `AGENT_QUESTION_*` in packages/shared/src/agent.ts.
pub const OPTIONS_MAX: usize = 6;
pub const QUESTION_LEN_MAX: usize = 120;
pub const OPTION_LEN_MAX: usize = 40;

/// Length in UTF-16 code units, the way the browser (and Zod's `.max`) counts a string's
/// characters: an astral emoji counts 2. The `reason` and `interests[]` limits of section 3 are
/// counted this way so the web never rejects a reply the api thought valid.
pub fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// The longest prefix of `s` of at most `max` UTF-16 code units, never splitting a character.
pub fn truncate_utf16(s: &str, max: usize) -> String {
    let mut used = 0;
    s.chars()
        .take_while(|c| {
            used += c.len_utf16();
            used <= max
        })
        .collect()
}

/// `{ "pointer", "detail" }`, one per broken field.
pub fn field_error(pointer: &str, detail: &str) -> Value {
    json!({ "pointer": pointer, "detail": detail })
}

/// Exactly `HH:MM`, 00:00 to 23:59, as minutes since midnight.
pub fn parse_hhmm(s: &str) -> Option<u32> {
    let b = s.as_bytes();
    if b.len() != 5 || b.get(2) != Some(&b':') {
        return None;
    }
    let h = two_digits(b.get(0..2)?)?;
    let m = two_digits(b.get(3..5)?)?;
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// `HH:MM` of the opening-hours data, where the hour may be 24 or more (past midnight).
pub fn parse_hours_time(s: &str) -> Option<u32> {
    let (h, m) = s.split_once(':')?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 {
        return None;
    }
    let h = h.bytes().try_fold(0u32, |acc, d| {
        d.is_ascii_digit().then(|| acc * 10 + u32::from(d - b'0'))
    })?;
    let m = two_digits(m.as_bytes())?;
    (h < 48 && m < 60).then_some(h * 60 + m)
}

fn two_digits(b: &[u8]) -> Option<u32> {
    match b {
        [a, c] if a.is_ascii_digit() && c.is_ascii_digit() => {
            Some(u32::from(a - b'0') * 10 + u32::from(c - b'0'))
        }
        _ => None,
    }
}

/// Minutes since midnight back to `HH:MM`.
pub fn format_hhmm(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// Exactly `YYYY-MM-DD`, a real date.
pub fn parse_day(s: &str) -> Option<NaiveDate> {
    let shape = s.len() == 10
        && s.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    if !shape {
        return None;
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

/// The key of `opening_hours` for a weekday.
pub fn weekday_key(day: Weekday) -> &'static str {
    match day {
        Weekday::Mon => "mon",
        Weekday::Tue => "tue",
        Weekday::Wed => "wed",
        Weekday::Thu => "thu",
        Weekday::Fri => "fri",
        Weekday::Sat => "sat",
        Weekday::Sun => "sun",
    }
}

/// `520000` as `520.000đ`, the way the web shows amounts.
pub fn vnd(amount: i64) -> String {
    let digits = amount.max(0).to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 2);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(ch);
    }
    out.push('đ');
    out
}

// ---------- TripRequest ----------

/// Section 3 TripRequest, after its rules passed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TripRequest {
    pub day: String,
    pub start: String,
    pub end: String,
    pub people: i64,
    pub budget_per_person_vnd: i64,
    pub interests: Vec<String>,
    /// The group's total for the day; absent for one person or a group without a total.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_budget_vnd: Option<i64>,
    /// The personal caps of the members who set one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub member_caps_vnd: Vec<i64>,
}

impl TripRequest {
    /// Section 3: the per-person amount in force, the lowest of the budget and the caps. One
    /// schedule costs every member the same, so the lowest cap decides.
    pub fn per_person_limit(&self) -> i64 {
        self.member_caps_vnd
            .iter()
            .copied()
            .fold(self.budget_per_person_vnd, i64::min)
            .max(0)
    }

    /// `per_person_limit` with the group total folded in (total / people, rounded down): the
    /// one amount a saved itinerary keeps (docs/contract/itineraries.md section 3.2).
    pub fn folded_limit(&self) -> i64 {
        let limit = self.per_person_limit();
        match self.group_budget_vnd {
            Some(total) if self.people > 0 => limit.min(total.max(0) / self.people),
            _ => limit,
        }
    }

    /// Minutes since midnight of `start` and `end`; the rules guarantee both parse.
    pub fn window(&self) -> (u32, u32) {
        (
            parse_hhmm(&self.start).unwrap_or(0),
            parse_hhmm(&self.end).unwrap_or(0),
        )
    }

    pub fn date(&self) -> Option<NaiveDate> {
        parse_day(&self.day)
    }

    /// The weekday key of `day`, and of the day before (for ranges past midnight).
    pub fn weekday_keys(&self) -> Option<(&'static str, &'static str)> {
        let d = self.date()?;
        Some((weekday_key(d.weekday()), weekday_key(d.weekday().pred())))
    }
}

/// Section 3 rules of a TripRequest at `prefix` (`/request`, or `` for the model's own).
/// Every broken field is reported.
pub fn parse_trip_request(value: Option<&Value>, prefix: &str) -> Result<TripRequest, Vec<Value>> {
    let mut errors = Vec::new();
    let Some(obj) = value.and_then(Value::as_object) else {
        let at = if prefix.is_empty() { "" } else { prefix };
        return Err(vec![field_error(at, "must be a TripRequest object")]);
    };
    let ptr = |name: &str| format!("{prefix}/{name}");

    let day = match obj.get("day").and_then(Value::as_str) {
        Some(d) if parse_day(d).is_some() => Some(d.to_string()),
        _ => {
            errors.push(field_error(
                &ptr("day"),
                "must be a real date as YYYY-MM-DD",
            ));
            None
        }
    };
    let time = |name: &str, errors: &mut Vec<Value>| match obj.get(name).and_then(Value::as_str) {
        Some(t) if parse_hhmm(t).is_some() => Some(t.to_string()),
        _ => {
            errors.push(field_error(&ptr(name), "must be HH:MM from 00:00 to 23:59"));
            None
        }
    };
    let start = time("start", &mut errors);
    let end = time("end", &mut errors);
    if let (Some(s), Some(e)) = (&start, &end)
        && parse_hhmm(e) <= parse_hhmm(s)
    {
        errors.push(field_error(&ptr("end"), "must be after start"));
    }

    let people = match obj.get("people").and_then(Value::as_i64) {
        Some(n) if (1..=PEOPLE_MAX).contains(&n) => Some(n),
        _ => {
            errors.push(field_error(
                &ptr("people"),
                "must be an integer from 1 to 20",
            ));
            None
        }
    };
    let budget = match obj.get("budgetPerPersonVnd").and_then(Value::as_i64) {
        Some(n) if (0..=MAX_VND).contains(&n) => Some(n),
        _ => {
            errors.push(field_error(
                &ptr("budgetPerPersonVnd"),
                "must be an integer from 0 to 9007199254740991",
            ));
            None
        }
    };

    let interests = match obj.get("interests") {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(list)) if list.len() <= INTERESTS_MAX => {
            let mut out = Vec::with_capacity(list.len());
            for (i, v) in list.iter().enumerate() {
                match v.as_str() {
                    Some(s) if (1..=INTEREST_LEN_MAX).contains(&utf16_len(s)) => {
                        out.push(s.to_string());
                    }
                    _ => errors.push(field_error(
                        &format!("{prefix}/interests/{i}"),
                        "must be a string of 1 to 40 characters",
                    )),
                }
            }
            Some(out)
        }
        Some(_) => {
            errors.push(field_error(
                &ptr("interests"),
                "must be an array of at most 10 strings",
            ));
            None
        }
    };

    let amount = |v: &Value| v.as_i64().filter(|n| (0..=MAX_VND).contains(n));
    let group_budget_vnd = match obj.get("groupBudgetVnd") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let n = amount(v);
            if n.is_none() {
                errors.push(field_error(
                    &ptr("groupBudgetVnd"),
                    "must be an integer from 0 to 9007199254740991",
                ));
            }
            n
        }
    };
    let mut member_caps_vnd = Vec::new();
    match obj.get("memberCapsVnd") {
        None | Some(Value::Null) => {}
        Some(Value::Array(list))
            if i64::try_from(list.len()).is_ok_and(|n| n <= people.unwrap_or(PEOPLE_MAX)) =>
        {
            for (i, v) in list.iter().enumerate() {
                match amount(v) {
                    Some(n) => member_caps_vnd.push(n),
                    None => errors.push(field_error(
                        &format!("{prefix}/memberCapsVnd/{i}"),
                        "must be an integer from 0 to 9007199254740991",
                    )),
                }
            }
        }
        Some(_) => errors.push(field_error(
            &ptr("memberCapsVnd"),
            "must be an array of amounts, no longer than people",
        )),
    }

    match (day, start, end, people, budget, interests) {
        (Some(day), Some(start), Some(end), Some(people), Some(budget), Some(interests))
            if errors.is_empty() =>
        {
            Ok(TripRequest {
                day,
                start,
                end,
                people,
                budget_per_person_vnd: budget,
                interests,
                group_budget_vnd,
                member_caps_vnd,
            })
        }
        _ => Err(errors),
    }
}

// ---------- request bodies ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaker {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatLine {
    pub role: Speaker,
    pub text: String,
}

/// One `{ question, answer }` of section 4.1 `answers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnswerPair {
    pub question: String,
    pub answer: String,
}

/// Section 4.1 body, after its rules passed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestBody {
    pub lines: Vec<ChatLine>,
    pub conversation_id: Option<Uuid>,
    pub answers: Option<Vec<AnswerPair>>,
    /// The group the turn plans for (section 3 "Lượt có nhóm"); `None` for a plan of one's own.
    pub trip_id: Option<Uuid>,
}

/// Section 4.2 body, after its rules passed. `pinned_ids` and `dropped_ids` are `[]` when absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleBody {
    pub request: TripRequest,
    pub place_ids: Vec<String>,
    pub pinned_ids: Vec<String>,
    pub dropped_ids: Vec<String>,
    pub conversation_id: Uuid,
    /// The body's group; the latest offer's group wins over it (section 4.2 `tripId`).
    pub trip_id: Option<Uuid>,
}

/// A conversation id: the hyphenated 36-character uuid form only (contract sections 4.1, 4.7).
/// `Uuid::parse_str` alone also takes braces, `urn:uuid:` and the simple form.
pub fn parse_conversation_id(s: &str) -> Option<Uuid> {
    if s.len() != 36 {
        return None;
    }
    Uuid::parse_str(s).ok()
}

/// The `conversationId` of sections 4.1 and 4.2; `null` counts as absent (which 4.2 reports).
fn conversation_id_field(obj: &Map<String, Value>, errors: &mut Vec<Value>) -> Option<Uuid> {
    match obj.get("conversationId") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let id = v.as_str().and_then(parse_conversation_id);
            if id.is_none() {
                errors.push(field_error(
                    "/conversationId",
                    "must be a conversation id, a hyphenated uuid",
                ));
            }
            id
        }
    }
}

/// The optional `tripId` of sections 4.1 and 4.2: a hyphenated uuid; `null` counts as absent.
fn trip_id_field(obj: &Map<String, Value>, errors: &mut Vec<Value>) -> Option<Uuid> {
    match obj.get("tripId") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let id = v.as_str().and_then(parse_conversation_id);
            if id.is_none() {
                errors.push(field_error(
                    "/tripId",
                    "must be null or a trip id, a hyphenated uuid",
                ));
            }
            id
        }
    }
}

fn answer_text(pair: &Value, name: &str, i: usize, errors: &mut Vec<Value>) -> Option<String> {
    match pair.get(name).and_then(Value::as_str) {
        Some(t) if (1..=MESSAGE_LEN_MAX).contains(&t.chars().count()) => Some(t.to_string()),
        _ => {
            errors.push(field_error(
                &format!("/answers/{i}/{name}"),
                "must be a string of 1 to 2000 characters",
            ));
            None
        }
    }
}

/// The optional `answers` of section 4.1; `null` counts as absent.
fn answers_field(obj: &Map<String, Value>, errors: &mut Vec<Value>) -> Option<Vec<AnswerPair>> {
    match obj.get("answers") {
        None | Some(Value::Null) => None,
        Some(Value::Array(list)) if (1..=ANSWERS_MAX).contains(&list.len()) => {
            let mut out = Vec::with_capacity(list.len());
            for (i, pair) in list.iter().enumerate() {
                let question = answer_text(pair, "question", i, errors);
                let answer = answer_text(pair, "answer", i, errors);
                if let (Some(question), Some(answer)) = (question, answer) {
                    out.push(AnswerPair { question, answer });
                }
            }
            Some(out)
        }
        Some(_) => {
            errors.push(field_error(
                "/answers",
                "must be an array of 1 to 4 { question, answer } pairs",
            ));
            None
        }
    }
}

/// Section 4.1 body.
pub fn parse_suggest_body(obj: &Map<String, Value>) -> Result<SuggestBody, Vec<Value>> {
    let mut errors = Vec::new();
    let conversation_id = conversation_id_field(obj, &mut errors);
    let answers = answers_field(obj, &mut errors);
    let trip_id = trip_id_field(obj, &mut errors);
    let Some(list) = obj.get("messages").and_then(Value::as_array) else {
        errors.push(field_error("/messages", "must be an array"));
        return Err(errors);
    };
    if list.is_empty() || list.len() > MESSAGES_MAX {
        errors.push(field_error("/messages", "must have 1 to 20 messages"));
        return Err(errors);
    }
    let mut lines = Vec::with_capacity(list.len());
    for (i, m) in list.iter().enumerate() {
        let role = match m.get("role").and_then(Value::as_str) {
            Some("user") => Some(Speaker::User),
            Some("assistant") => Some(Speaker::Assistant),
            _ => {
                errors.push(field_error(
                    &format!("/messages/{i}/role"),
                    "must be \"user\" or \"assistant\"",
                ));
                None
            }
        };
        let text = match m.get("text").and_then(Value::as_str) {
            Some(t) if !t.trim().is_empty() && t.chars().count() <= MESSAGE_LEN_MAX => {
                Some(t.to_string())
            }
            _ => {
                errors.push(field_error(
                    &format!("/messages/{i}/text"),
                    "must be a string of 1 to 2000 characters, not only spaces",
                ));
                None
            }
        };
        if let (Some(role), Some(text)) = (role, text) {
            lines.push(ChatLine { role, text });
        }
    }
    // An invalid role is already reported above; a valid one must be `user` on the last message.
    let last = list.len() - 1;
    if list
        .last()
        .and_then(|m| m.get("role"))
        .and_then(Value::as_str)
        == Some("assistant")
    {
        errors.push(field_error(
            &format!("/messages/{last}/role"),
            "the last message must be from the user",
        ));
    }
    if errors.is_empty() {
        Ok(SuggestBody {
            lines,
            conversation_id,
            answers,
            trip_id,
        })
    } else {
        Err(errors)
    }
}

/// `p` and three digits, like the `places.id` check.
pub fn is_place_id(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 4 && b.first() == Some(&b'p') && b.iter().skip(1).all(u8::is_ascii_digit)
}

/// An optional list of place ids of section 4.2 (`pinnedIds`, `droppedIds`); `null` counts as
/// absent. `allowed` says whether an id may appear, with the detail when it may not.
fn id_list_field(
    obj: &Map<String, Value>,
    name: &str,
    allowed: impl Fn(&str) -> Result<(), &'static str>,
    errors: &mut Vec<Value>,
) -> Vec<String> {
    let mut out = Vec::new();
    match obj.get(name) {
        None | Some(Value::Null) => {}
        Some(Value::Array(list)) if list.len() <= PLACE_IDS_MAX => {
            let mut seen = HashSet::new();
            for (i, v) in list.iter().enumerate() {
                let pointer = format!("/{name}/{i}");
                match v.as_str().map(|id| (id, allowed(id))) {
                    Some((id, Ok(()))) => {
                        if seen.insert(id) {
                            out.push(id.to_string());
                        } else {
                            errors.push(field_error(&pointer, "is a duplicate"));
                        }
                    }
                    Some((_, Err(detail))) => errors.push(field_error(&pointer, detail)),
                    None => {
                        errors.push(field_error(&pointer, "must be a place id such as \"p001\""))
                    }
                }
            }
        }
        Some(_) => errors.push(field_error(
            &format!("/{name}"),
            "must be an array of at most 12 place ids",
        )),
    }
    out
}

/// Section 4.2 body. `droppedIds` is checked for its shape only: step 6 reads `placeIds` alone.
pub fn parse_schedule_body(obj: &Map<String, Value>) -> Result<ScheduleBody, Vec<Value>> {
    let mut errors = Vec::new();
    let request = parse_trip_request(obj.get("request"), "/request")
        .map_err(|e| errors.extend(e))
        .ok();

    let mut ids = Vec::new();
    let errors_before_place_ids = errors.len();
    match obj.get("placeIds").and_then(Value::as_array) {
        Some(list) if (1..=PLACE_IDS_MAX).contains(&list.len()) => {
            let mut seen = HashSet::new();
            for (i, v) in list.iter().enumerate() {
                match v.as_str() {
                    Some(id) if is_place_id(id) => {
                        if seen.insert(id) {
                            ids.push(id.to_string());
                        } else {
                            errors.push(field_error(&format!("/placeIds/{i}"), "is a duplicate"));
                        }
                    }
                    _ => errors.push(field_error(
                        &format!("/placeIds/{i}"),
                        "must be a place id such as \"p001\"",
                    )),
                }
            }
        }
        _ => errors.push(field_error(
            "/placeIds",
            "must be an array of 1 to 12 place ids",
        )),
    }

    // Membership in placeIds is only judged against a valid placeIds; otherwise every pinned id
    // would also be reported, for a mistake that is only in /placeIds.
    let place_ids_valid = errors.len() == errors_before_place_ids;
    let kept = |id: &str| ids.iter().any(|k| k == id);
    let pinned_ids = id_list_field(
        obj,
        "pinnedIds",
        |id| {
            if !place_ids_valid || kept(id) {
                Ok(())
            } else {
                Err("must be one of placeIds")
            }
        },
        &mut errors,
    );
    let dropped_ids = id_list_field(
        obj,
        "droppedIds",
        |id| {
            if !is_place_id(id) {
                Err("must be a place id such as \"p001\"")
            } else if kept(id) {
                Err("must not be one of placeIds")
            } else {
                Ok(())
            }
        },
        &mut errors,
    );

    let present = !matches!(obj.get("conversationId"), None | Some(Value::Null));
    let conversation_id = conversation_id_field(obj, &mut errors);
    let trip_id = trip_id_field(obj, &mut errors);
    if !present {
        errors.push(field_error(
            "/conversationId",
            "is required: the id of one of your conversations",
        ));
    }

    match (request, conversation_id) {
        (Some(request), Some(conversation_id)) if errors.is_empty() => Ok(ScheduleBody {
            request,
            place_ids: ids,
            pinned_ids,
            dropped_ids,
            conversation_id,
            trip_id,
        }),
        _ => Err(errors),
    }
}

/// Section 4.7: the server-written `text` of a `selection` message. `names` are the kept
/// places' names in `placeIds` order; pinned and dropped places are only counted, so the text
/// stays short whatever the user chose.
pub fn selection_text(names: &[&str], pinned: usize, dropped: usize) -> String {
    let shown: Vec<String> = names
        .iter()
        .take(SELECTION_NAMES_MAX)
        .map(|n| n.chars().take(SELECTION_NAME_LEN_MAX).collect())
        .collect();
    let mut text = format!("Xếp lịch với {} điểm: {}", names.len(), shown.join(", "));
    if let Some(more) = names
        .len()
        .checked_sub(SELECTION_NAMES_MAX)
        .filter(|n| *n > 0)
    {
        text.push_str(&format!(" và {more} điểm khác"));
    }
    text.push('.');
    if pinned > 0 {
        text.push_str(&format!(" Ghim {pinned} điểm."));
    }
    if dropped > 0 {
        text.push_str(&format!(" Bỏ {dropped} điểm."));
    }
    text
}

/// Section 4.7 `payload` of a `selection` message: the three lists of the 4.2 request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionPayload<'a> {
    pub place_ids: &'a [String],
    pub pinned_ids: &'a [String],
    pub dropped_ids: &'a [String],
}

// ---------- place data ----------

/// One row of `places`, the columns the agent uses.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub category: String,
    pub district: String,
    pub indoor_outdoor: String,
    pub ticket_price_vnd: Option<i64>,
    pub price_level: i64,
    pub typical_duration_min: i64,
    /// `mon`..`sun` → `[["HH:MM","HH:MM"], ...]`; an end of 24:00 or later is past midnight.
    pub opening_hours: HashMap<String, Vec<Vec<String>>>,
    #[serde(default)]
    pub interests: Vec<String>,
}

impl Place {
    /// Opening ranges of a weekday key in minutes, the end possibly past 24:00.
    /// A malformed range in the data is skipped, never read as open.
    pub fn ranges(&self, key: &str) -> Vec<(u32, u32)> {
        self.opening_hours
            .get(key)
            .map(|list| {
                list.iter()
                    .filter_map(|r| match r.as_slice() {
                        [open, close] => {
                            let (o, c) = (parse_hours_time(open)?, parse_hours_time(close)?);
                            (c > o).then_some((o, c))
                        }
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// data/README.md: a place is a candidate only when it opens on some day.
    pub fn has_hours(&self) -> bool {
        ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
            .iter()
            .any(|k| !self.ranges(k).is_empty())
    }
}

/// One row of `menu_items`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MenuItem {
    pub item_id: String,
    pub place_id: String,
    pub name: String,
    pub kind: String,
    pub price_vnd: i64,
}

/// Motorbike minutes from one place to another (`travel_times`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TravelTime {
    pub from_place_id: String,
    pub to_place_id: String,
    pub minutes: i64,
}

/// Everything the schedule rules read, loaded once per request for the chosen places.
#[derive(Debug, Clone, Default)]
pub struct PlaceData {
    pub places: HashMap<String, Place>,
    pub menus: HashMap<String, Vec<MenuItem>>,
    pub travel: HashMap<(String, String), i64>,
}

impl PlaceData {
    pub fn new(places: Vec<Place>, menu: Vec<MenuItem>, travel: Vec<TravelTime>) -> Self {
        let mut menus: HashMap<String, Vec<MenuItem>> = HashMap::new();
        for m in menu {
            menus.entry(m.place_id.clone()).or_default().push(m);
        }
        Self {
            places: places.into_iter().map(|p| (p.id.clone(), p)).collect(),
            menus,
            travel: travel
                .into_iter()
                .map(|t| ((t.from_place_id, t.to_place_id), t.minutes))
                .collect(),
        }
    }

    pub fn item(&self, place_id: &str, item_id: &str) -> Option<&MenuItem> {
        self.menus
            .get(place_id)
            .and_then(|items| items.iter().find(|i| i.item_id == item_id))
    }

    pub fn minutes(&self, from: &str, to: &str) -> Option<i64> {
        if from == to {
            return Some(0);
        }
        self.travel
            .get(&(from.to_string(), to.to_string()))
            .copied()
    }
}

// ---------- response views ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateView {
    pub place_id: String,
    pub name: String,
    pub category: String,
    pub district: String,
    pub indoor_outdoor: String,
    pub ticket_price_vnd: Option<i64>,
    pub score: u8,
    pub reason: String,
    /// Section 3 Candidate: sent only when `true`, for a place the server added (section 4.1).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub added_by_server: bool,
}

impl CandidateView {
    /// Every field but `score` and `reason` comes from the data (section 3 Candidate).
    pub fn new(place: &Place, score: u8, reason: String) -> Self {
        Self {
            place_id: place.id.clone(),
            name: place.name.clone(),
            category: place.category.clone(),
            district: place.district.clone(),
            indoor_outdoor: place.indoor_outdoor.clone(),
            ticket_price_vnd: place.ticket_price_vnd.map(crate::plans::validator::clamp),
            score,
            reason,
            added_by_server: false,
        }
    }

    /// Section 4.1: a place the server added to reach enough; the model never scored it.
    pub fn added(place: &Place) -> Self {
        Self {
            added_by_server: true,
            ..Self::new(place, 0, ADDED_REASON.to_string())
        }
    }
}

/// Section 3 Question: one thing the agent asks, with options to tap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionView {
    pub id: String,
    pub text: String,
    pub options: Vec<String>,
    pub multiple: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SuggestReply {
    /// `questions` is always sent, empty for a free question or a refusal (section 4.1).
    Question {
        text: String,
        questions: Vec<QuestionView>,
        /// Section 4.4 "Lượt 4.1 không còn phần nào": the fixed question that ends a plan whose
        /// suggest share is spent; the next suggest turn starts a new plan.
        limit_reached: bool,
    },
    Candidates {
        text: String,
        request: TripRequest,
        candidates: Vec<CandidateView>,
        warnings: Vec<String>,
        /// A tool call was refused past the suggest share, or the deadline hit (section 4.1
        /// `limitReached`): the web shows a red warning on the candidates.
        limit_reached: bool,
    },
}

/// 2^53 − 1: the largest integer a JavaScript client reads exactly.
pub const MAX_SAFE_INT: u64 = 9_007_199_254_740_991;

/// The `202` of sections 4.1 and 4.2: the turn's conversation, the id of the user's message
/// just saved (`text`, `answers` or `selection`), and the model's context window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestAcceptedView {
    pub conversation_id: Uuid,
    pub message_id: i64,
    pub context_limit: u64,
}

impl SuggestAcceptedView {
    pub fn new(conversation_id: Uuid, message_id: i64, context_limit: u64) -> Self {
        Self {
            conversation_id,
            message_id,
            context_limit: context_limit.clamp(1, MAX_SAFE_INT),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    pub item_id: String,
    pub name: String,
    pub unit_price_vnd: i64,
    pub quantity: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StopView {
    pub place_id: String,
    pub name: String,
    pub start: String,
    pub end: String,
    pub travel_minutes_from_previous: Option<i64>,
    pub items: Vec<ItemView>,
    pub cost_per_person_vnd: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CostView {
    pub per_person_vnd: i64,
    pub people: i64,
    pub total_vnd: i64,
    /// The per-person amount in force (`TripRequest::per_person_limit`).
    pub budget_per_person_vnd: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_budget_vnd: Option<i64>,
}

/// Section 3 Violation. `placeId`, `amountVnd` and `limitVnd` are absent, never `null`,
/// when they do not apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Violation {
    pub rule: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount_vnd: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_vnd: Option<i64>,
}

/// Section 4.5 "Ngày lễ": the RuleWarning of a trip day that is a public holiday named `name`.
/// `day` is `YYYY-MM-DD`; the message shows it as `dd/mm`.
pub fn public_holiday_warning(day: &str, name: &str) -> Violation {
    let shown = parse_day(day).map_or_else(|| day.to_string(), |d| d.format("%d/%m").to_string());
    Violation {
        rule: "public-holiday",
        message: format!(
            "Ngày {shown} là ngày lễ ({name}): nhiều nơi đông hơn, giờ mở có thể khác."
        ),
        place_id: None,
        amount_vnd: None,
        limit_vnd: None,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleReply {
    pub text: String,
    pub stops: Vec<StopView>,
    pub cost: CostView,
    pub violations: Vec<Violation>,
    pub complete: bool,
    /// The turn hit 12 tool calls, the deadline or 2 repair rounds (contract section 3
    /// ScheduleReply): the web shows a red warning even when `complete` is true.
    pub limit_reached: bool,
    /// Section 3: tool calls of this turn, the server's seeded ones included; they count toward
    /// the plan's 12 (section 4.4).
    pub tool_calls: usize,
    /// Section 3: agent seconds of this turn, rounded up to the millisecond.
    pub seconds: f64,
    /// Section 3: times the server sent a draft's violations back to the model (0 to 2).
    pub repair_rounds: usize,
    /// Section 3: the `rule` of every violation of the drafts sent back for repair, in the
    /// order found, repeats kept. The last draft's violations are in `violations` instead.
    pub violations_blocked: Vec<&'static str>,
    pub warnings: Vec<String>,
    /// Section 3 RuleWarning: what the rules could not check (`rain-unchecked` on a day
    /// without a forecast). Never blocks and never counts towards `complete`.
    pub rule_warnings: Vec<Violation>,
    /// Section 4.5 "Ngày đi hợp lý": what the returned schedule still lacks to be a good day
    /// (a meal, a filled afternoon, a short route). Never blocks, same shape as a RuleWarning.
    pub advice: Vec<Violation>,
}

// ---------- chat history views (sections 4.6, 4.7) ----------

/// UTC with milliseconds, as sections 4.6 and 4.7 write timestamps.
fn timestamp(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSummaryView {
    pub id: Uuid,
    pub title: String,
    pub updated_at: String,
}

/// The `200` of section 4.6.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConversationListView {
    pub conversations: Vec<ConversationSummaryView>,
}

impl ConversationListView {
    pub fn new(list: &[ConversationSummary]) -> Self {
        Self {
            conversations: list
                .iter()
                .map(|c| ConversationSummaryView {
                    id: c.id,
                    title: c.title.clone(),
                    updated_at: timestamp(c.updated_at),
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageView {
    pub id: i64,
    pub role: Role,
    pub kind: MessageKind,
    pub text: String,
    pub payload: Option<Value>,
    pub context_tokens: Option<u32>,
    pub created_at: String,
}

impl MessageView {
    fn new(m: &StoredMessage) -> Self {
        Self {
            id: m.id,
            role: m.role,
            kind: m.kind,
            text: m.text.clone(),
            payload: m.payload.clone(),
            context_tokens: m.context_tokens,
            created_at: timestamp(m.created_at),
        }
    }
}

/// The `200` of section 4.7.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConversationView {
    pub id: Uuid,
    pub title: String,
    pub messages: Vec<MessageView>,
}

impl ConversationView {
    pub fn new(c: &Conversation) -> Self {
        Self {
            id: c.id,
            title: c.title.clone(),
            messages: c.messages.iter().map(MessageView::new).collect(),
        }
    }
}
