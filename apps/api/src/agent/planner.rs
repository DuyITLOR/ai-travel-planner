//! The planning step of `/agent/suggest`, run once before the tool loop of `agent::run`.
//!
//! One model call without tools turns the conversation into a plan: either a question (some
//! trip information is missing) or the trip request plus a few searches. The server checks the
//! plan like any other model output and runs the searches itself, checking each one in code:
//! too few places widens the search once, places whose ticket is over the budget per person
//! are dropped. The results reach the loop as if the model had called `search_places`, and
//! each search run counts toward the plan's tool calls, within the 7 its suggest turns share
//! (contract section 4.4).
//!
//! `Progress` is the server's record of those searches and of the ones the model adds in the
//! loop. Before each model call the loop writes it as one short note, so the model reads what
//! is done instead of working it out from the whole history; a call repeated with the same
//! arguments gets the earlier result back without running again, though it still counts
//! (contract section 4.4). A plan that cannot be used is skipped, and the loop runs as it
//! would without a planner.
//!
//! A question of the plan carries the Questions of contract section 3: the options of the four
//! TripRequest fields are built here, never taken from the model: a proposed question about one
//! of them is replaced by the server's, the others are only trimmed and bounded (contract
//! section 4.1).

use std::collections::HashMap;

use chrono::{Datelike, Days, NaiveDate, Weekday};
use serde_json::{Map, Value, json};
use tokio::time::Instant;

use super::{
    llm::{Message, ToolCall},
    model::{
        ChatLine, INTEREST_LEN_MAX, INTERESTS_MAX, OPTION_LEN_MAX, OPTIONS_MAX, QUESTION_LEN_MAX,
        QUESTIONS_MAX, QuestionView, Speaker, TripRequest, parse_trip_request, truncate_utf16,
        utf16_len, vnd,
    },
    store::{PlaceStore, StoreError},
    tools::{CATEGORIES, INTERESTS, SEARCH_RESULTS_MAX, run_suggest_tool},
};

/// Searches one plan may ask for (section 4.4); each run counts toward the 7 tool calls the
/// suggest turns of the plan share, and none runs past them.
pub const PLAN_SEARCHES_MAX: usize = 4;
/// Places each planned search returns: 4 searches of 8 keep the loop's context small.
pub const PLAN_RESULTS_PER_SEARCH: usize = 8;
/// A planned search with fewer places than this is run once more without district and
/// interest.
pub const PLAN_MIN_RESULTS: usize = 3;

/// A TripRequest field the server asks about with its own options (contract section 3
/// Question, ids `day`, `time`, `people`, `budget`). The order is the order of the questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    Day,
    Time,
    People,
    Budget,
}

const ALL_FIELDS: [Field; 4] = [Field::Day, Field::Time, Field::People, Field::Budget];

impl Field {
    fn from_id(id: &str) -> Option<Self> {
        match id {
            "day" => Some(Self::Day),
            "time" => Some(Self::Time),
            "people" => Some(Self::People),
            "budget" => Some(Self::Budget),
            _ => None,
        }
    }
}

/// Sorted in question order, each field once.
fn normalise(mut fields: Vec<Field>) -> Vec<Field> {
    fields.sort();
    fields.dedup();
    fields
}

/// The field a `parse_trip_request` error points at, `None` for any other pointer.
fn field_at(error: &Value) -> Option<Field> {
    let pointer = error.get("pointer").and_then(Value::as_str).unwrap_or("");
    match pointer.split('/').nth(1).unwrap_or("") {
        "day" => Some(Field::Day),
        "start" | "end" => Some(Field::Time),
        "people" => Some(Field::People),
        "budgetPerPersonVnd" => Some(Field::Budget),
        _ => None,
    }
}

/// The fields behind the errors of `parse_trip_request`, mapped like `missing_info_question`:
/// a pointer of `""` (no request object) or one it does not know asks for all four.
pub fn fields_of(errors: &[Value]) -> Vec<Field> {
    let mut out = Vec::new();
    for e in errors {
        match field_at(e) {
            Some(f) => out.push(f),
            None => out.extend(ALL_FIELDS),
        }
    }
    normalise(out)
}

/// The fields a partial `request` of a question leaves missing. Only a request object with at
/// least one TripRequest field set says anything: an off-topic question has none, so it asks
/// nothing. Errors on other pointers (interests) are not a field the server asks about.
fn fields_missing_from(request: Option<&Value>) -> Vec<Field> {
    let Some(obj) = request.and_then(Value::as_object) else {
        return Vec::new();
    };
    let partial = ["day", "start", "end", "people", "budgetPerPersonVnd"]
        .iter()
        .any(|k| obj.get(*k).is_some_and(|v| !v.is_null()));
    if !partial {
        return Vec::new();
    }
    match parse_trip_request(clean_interests(request).as_ref(), "") {
        Ok(_) => Vec::new(),
        Err(errors) => normalise(errors.iter().filter_map(field_at).collect()),
    }
}

/// The question line used when the planner asks something without writing one.
const QUESTION_FALLBACK_TEXT: &str =
    "Mình cần thêm vài thông tin để lên lịch. Bạn chọn giúp mình bên dưới nhé.";

/// Section 4.1: a TripRequest that breaks the rules counts as missing information.
pub fn missing_info_question(errors: &[Value]) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for e in errors {
        let pointer = e.get("pointer").and_then(Value::as_str).unwrap_or("");
        let part = match pointer.split('/').nth(1).unwrap_or("") {
            "day" => "ngày đi",
            "start" | "end" => "giờ bắt đầu và kết thúc",
            "people" => "số người (1–20)",
            "budgetPerPersonVnd" => "mức chi tối đa mỗi người",
            "interests" => "sở thích",
            _ => "ngày, khung giờ, số người và mức chi mỗi người",
        };
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    format!(
        "Mình cần thêm thông tin để lên lịch: {}. Bạn cho mình biết nhé?",
        parts.join(", ")
    )
}

/// The first `weekday` strictly after `today`: on a Saturday, "next Saturday" is in 7 days.
fn next_weekday(today: NaiveDate, weekday: Weekday) -> Option<NaiveDate> {
    let now = today.weekday().num_days_from_monday();
    let target = weekday.num_days_from_monday();
    let ahead = match (target + 7 - now) % 7 {
        0 => 7,
        n => n,
    };
    today.checked_add_days(Days::new(u64::from(ahead)))
}

/// The day options, one per date: when tomorrow is Saturday, "next Saturday" is dropped.
fn day_options(today: NaiveDate) -> Vec<String> {
    let dates = [
        ("Hôm nay", Some(today)),
        ("Ngày mai", today.checked_add_days(Days::new(1))),
        ("Thứ Bảy tới", next_weekday(today, Weekday::Sat)),
        ("Chủ nhật tới", next_weekday(today, Weekday::Sun)),
    ];
    let mut seen: Vec<NaiveDate> = Vec::new();
    let mut out = Vec::new();
    for (label, date) in dates {
        let Some(date) = date else { continue };
        if seen.contains(&date) {
            continue;
        }
        seen.push(date);
        out.push(format!("{label} ({})", date.format("%Y-%m-%d")));
    }
    out
}

/// The question of one TripRequest field, its options fixed by the server; `today` is the
/// Vietnam date of the request.
pub fn core_question(field: Field, today: NaiveDate) -> QuestionView {
    let (id, text, options) = match field {
        Field::Day => ("day", "Bạn đi ngày nào?", day_options(today)),
        Field::Time => (
            "time",
            "Bạn đi trong khung giờ nào?",
            [
                "Cả ngày 08:00–20:00",
                "Buổi sáng 08:00–12:00",
                "Buổi chiều 13:00–18:00",
                "Buổi tối 17:00–22:00",
            ]
            .map(String::from)
            .to_vec(),
        ),
        Field::People => (
            "people",
            "Nhóm bạn đi mấy người?",
            [1, 2, 4, 6].map(|n| format!("{n} người")).to_vec(),
        ),
        Field::Budget => (
            "budget",
            "Mỗi người chi tối đa khoảng bao nhiêu?",
            [200_000, 500_000, 1_000_000, 2_000_000]
                .map(|a| format!("{} mỗi người", vnd(a)))
                .to_vec(),
        ),
    };
    QuestionView {
        id: id.into(),
        text: text.into(),
        options,
        multiple: false,
    }
}

/// Trimmed, then cut to `max` UTF-16 units; `None` when nothing is left.
fn bounded(v: &Value, max: usize) -> Option<String> {
    let t = truncate_utf16(v.as_str()?.trim(), max);
    (!t.is_empty()).then_some(t)
}

/// The TripRequest field a proposed question is about: its `about` tag, or, when the tag is
/// missing or names no field, what its text asks (H1: the model may forget to tag). `None`
/// keeps the question the model's.
fn about(question: &Value) -> Option<Field> {
    question
        .get("about")
        .and_then(Value::as_str)
        .and_then(Field::from_id)
        .or_else(|| {
            question
                .get("text")
                .and_then(Value::as_str)
                .and_then(field_asked_by)
        })
}

/// Phrases that only a question about one of the four fields uses.
const FIELD_PHRASES: [(Field, &[&str]); 4] = [
    (
        Field::Day,
        &[
            "ngày nào",
            "hôm nào",
            "ngày đi",
            "đi ngày",
            "thứ mấy",
            "ngày mấy",
        ],
    ),
    (
        Field::Time,
        &["mấy giờ", "khung giờ", "giờ nào", "buổi nào", "đi lúc nào"],
    ),
    (
        Field::People,
        &["mấy người", "bao nhiêu người", "số người", "đi cùng mấy"],
    ),
    (
        Field::Budget,
        &[
            "ngân sách",
            "chi bao nhiêu",
            "chi tối đa",
            "mức chi",
            "bao nhiêu tiền",
            "chi phí mỗi người",
        ],
    ),
];

/// The field a question's text asks about, if it uses one of `FIELD_PHRASES`.
fn field_asked_by(text: &str) -> Option<Field> {
    let text = text.to_lowercase();
    FIELD_PHRASES
        .iter()
        .find(|(_, phrases)| phrases.iter().any(|p| text.contains(p)))
        .map(|(field, _)| *field)
}

/// The fields the model's proposed questions are about: the server asks those with its own
/// options, so the model's options for them never reach the client (contract section 4.1).
pub fn fields_asked(value: Option<&Value>) -> Vec<Field> {
    normalise(
        value
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(about)
            .collect(),
    )
}

/// The questions the model proposes beyond the four fields, bounded by contract section 3: a
/// question about one of the four fields goes (see `fields_asked`), a question without text
/// goes, empty or repeated options go, ids are `q1`… in order.
pub fn extra_questions(value: Option<&Value>) -> Vec<QuestionView> {
    let mut out: Vec<QuestionView> = Vec::new();
    for q in value.and_then(Value::as_array).into_iter().flatten() {
        if out.len() >= QUESTIONS_MAX {
            break;
        }
        if about(q).is_some() {
            continue;
        }
        let Some(text) = q.get("text").and_then(|t| bounded(t, QUESTION_LEN_MAX)) else {
            continue;
        };
        let mut options: Vec<String> = Vec::new();
        for o in q
            .get("options")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if options.len() >= OPTIONS_MAX {
                break;
            }
            if let Some(o) = bounded(o, OPTION_LEN_MAX)
                && !options.contains(&o)
            {
                options.push(o);
            }
        }
        out.push(QuestionView {
            id: format!("q{}", out.len() + 1),
            text,
            options,
            multiple: q.get("multiple").and_then(Value::as_bool).unwrap_or(false),
        });
    }
    out
}

/// The questions of a `question` reply: one per missing field in field order, then the
/// model's, at most 4 in all (contract section 4.1).
pub fn build_questions(
    missing: &[Field],
    extra: Vec<QuestionView>,
    today: NaiveDate,
) -> Vec<QuestionView> {
    normalise(missing.to_vec())
        .into_iter()
        .map(|f| core_question(f, today))
        .chain(extra)
        .take(QUESTIONS_MAX)
        .collect()
}

/// The plan's `interests` cut to what section 3 allows (strings of 1 to 40 characters, at most
/// 10), so a bad interest never turns into a question without a field to ask about.
fn clean_interests(request: Option<&Value>) -> Option<Value> {
    let mut request = request?.clone();
    if let Some(obj) = request.as_object_mut()
        && let Some(interests) = obj.get_mut("interests")
        && !interests.is_null()
    {
        let kept: Vec<Value> = interests
            .as_array()
            .into_iter()
            .flatten()
            .filter(|i| {
                i.as_str()
                    .is_some_and(|s| (1..=INTEREST_LEN_MAX).contains(&utf16_len(s)))
            })
            .take(INTERESTS_MAX)
            .cloned()
            .collect();
        *interests = Value::Array(kept);
    }
    Some(request)
}

/// What the planner decided, after the server checked it.
#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// Information is missing: ask the user, no tool runs. `missing` are the fields the server
    /// asks about with its own options, `extra` the model's own questions, already bounded.
    Ask {
        text: String,
        missing: Vec<Field>,
        extra: Vec<QuestionView>,
    },
    /// The trip request and the searches to run for it, already sanitised.
    Search {
        request: TripRequest,
        searches: Vec<Value>,
    },
}

pub fn plan_prompt(today: NaiveDate, weekday: &str) -> String {
    format!(
        "Bạn là bước LẬP KẾ HOẠCH của Agent du lịch MỘT NGÀY ở TP.HCM. Hôm nay là {weekday}, {today} \
(giờ Việt Nam). Bạn KHÔNG gọi tool và KHÔNG chọn địa điểm: chỉ đọc hội thoại rồi nói server cần tìm gì.\n\
Cần đủ: ngày (YYYY-MM-DD), giờ bắt đầu và kết thúc (HH:MM), số người (1–20), mức chi tối đa mỗi người (VND). \
Thiếu thứ nào, hoặc người dùng hỏi chuyện không phải lập lịch ở TP.HCM, thì trả dạng question; đừng đoán.\n\
Đủ thông tin thì trả dạng plan với 1–{max} lượt tìm, lập lần lượt theo các bước:\n\
1. Xem khung giờ có bữa nào: có bữa trưa khi khung giờ chứa trọn 11:30–13:00, có bữa tối khi chứa trọn \
18:30–20:00.\n\
2. Có bữa nào thì dành MỘT lượt tìm cho điểm ăn: category restaurant hoặc street_food, loại nào hợp sở \
thích và mức chi hơn.\n\
3. Các lượt còn lại mỗi lượt một category KHÁC NHAU hợp với sở thích; không tìm hai lượt cùng category.\n\
4. Khung giờ kéo dài sau 18:00 thì một lượt nên là loại còn mở buổi tối (nightlife, market, \
shopping_mall, entertainment) nếu hợp sở thích.\n\
5. Người dùng nêu khu vực thì dùng cùng district cho các lượt tìm để các điểm gần nhau; không nêu thì \
bỏ district.\n\
category thuộc: {categories}. interest (tuỳ chọn) thuộc: {interests}. \
district (tuỳ chọn) là một phần tên quận, vd \"Quận 1\". maxPriceLevel (tuỳ chọn) 1–4.\n\
Ở dạng question, missing liệt kê các trường còn thiếu, chỉ gồm day, time, people, budget; server tự tạo \
câu hỏi và lựa chọn cho các trường đó nên ĐỪNG đặt câu hỏi hay lựa chọn nào cho chúng. request (tuỳ chọn) \
ghi những gì người dùng đã nói rõ về chuyến đi, trường chưa biết thì bỏ. questions (tuỳ chọn, \
tối đa {questions_max} câu, mỗi câu tối đa {options_max} lựa chọn ngắn) chỉ dành cho điều khác, vd sở thích; \
mỗi câu ghi about là day, time, people, budget hoặc other (câu nói về điều gì). \
Chuyện không phải lập lịch thì missing và questions để rỗng và BỎ request.\n\
Viết `text` bằng chữ thường, không dùng markdown (không `**`, `#`, gạch đầu dòng `-`/`*`, bảng hay \
code block); xuống dòng bình thường nếu cần.\n\
Trả lời CHỈ là một JSON object, không thêm chữ nào khác, theo một trong hai dạng:\n\
{{\"kind\":\"question\",\"text\":\"<câu hỏi tiếng Việt>\",\"missing\":[\"day\",\"people\"],\
\"request\":{{\"start\":\"09:00\",\"end\":\"18:00\",\"budgetPerPersonVnd\":500000,\"interests\":[\"bảo tàng\"]}},\
\"questions\":[{{\"about\":\"other\",\"text\":\"<câu hỏi thêm>\",\"options\":[\"<lựa chọn>\"],\"multiple\":true}}]}}\n\
{{\"kind\":\"plan\",\"request\":{{\"day\":\"YYYY-MM-DD\",\"start\":\"HH:MM\",\"end\":\"HH:MM\",\"people\":4,\
\"budgetPerPersonVnd\":500000,\"interests\":[\"bảo tàng\"]}},\
\"searches\":[{{\"category\":\"museum\"}},{{\"category\":\"cafe\",\"district\":\"Quận 1\"}}]}}",
        max = PLAN_SEARCHES_MAX,
        questions_max = QUESTIONS_MAX,
        options_max = OPTIONS_MAX,
        categories = CATEGORIES.join(", "),
        interests = INTERESTS.join(", "),
    )
}

/// The planning call's messages: its own system prompt, the conversation, then a reminder of
/// the format, since the last thing the model reads is the user's request in prose.
pub fn plan_messages(prompt: String, lines: &[ChatLine]) -> Vec<Message> {
    let mut messages = vec![Message::System(prompt)];
    messages.extend(lines.iter().map(|l| match l.role {
        Speaker::User => Message::User(l.text.clone()),
        Speaker::Assistant => Message::Assistant {
            content: Some(l.text.clone()),
            tool_calls: Vec::new(),
        },
    }));
    messages.push(Message::User(
        "Trả lời CHỈ bằng một JSON object theo một trong hai dạng đã nêu.".into(),
    ));
    messages
}

/// The one reminder after a plan in the wrong format (contract section 4.4).
pub fn plan_reminder(why: &str) -> String {
    format!(
        "Câu trả lời chưa đúng định dạng ({why}). Trả lời lại CHỈ bằng một JSON object theo một \
         trong hai dạng đã nêu."
    )
}

/// One search of the plan, kept to the filters `search_places` knows. The day comes from the
/// checked request, never from the model: places closed all that day are left out, while one
/// open only part of the trip's hours stays, since the schedule can visit it then. `None` for
/// a search with no valid category, so a plan cannot ask for "everything".
fn sanitise_search(search: &Value, request: &TripRequest) -> Option<Value> {
    let category = search
        .get("category")
        .and_then(Value::as_str)
        .filter(|c| CATEGORIES.contains(c))?;
    let mut args = Map::new();
    args.insert("category".into(), json!(category));
    if let Some(i) = search
        .get("interest")
        .and_then(Value::as_str)
        .filter(|i| INTERESTS.contains(i))
    {
        args.insert("interest".into(), json!(i));
    }
    if let Some(d) = search
        .get("district")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        args.insert(
            "district".into(),
            json!(d.chars().take(60).collect::<String>()),
        );
    }
    if let Some(p) = search
        .get("maxPriceLevel")
        .and_then(Value::as_i64)
        .filter(|p| (1..=4).contains(p))
    {
        args.insert("maxPriceLevel".into(), json!(p));
    }
    args.insert("day".into(), json!(request.day));
    args.insert("limit".into(), json!(PLAN_RESULTS_PER_SEARCH));
    Some(Value::Object(args))
}

/// Why a plan cannot be used. Only a plan in the wrong format gets the one reminder of section
/// 4.4; a plan in the right format with nothing usable in it falls back to the loop at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanError {
    /// Not a JSON object, or neither of the two kinds.
    Format(&'static str),
    /// The right format without a usable question or search.
    Content(&'static str),
}

impl PlanError {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Format(why) | Self::Content(why) => why,
        }
    }
}

/// The planner's answer, checked. `Err` means the plan is unusable and the loop runs alone. A
/// plan whose request breaks the rules asks for the broken fields at once (section 4.1).
pub fn parse_plan(content: &str) -> Result<Plan, PlanError> {
    let v =
        super::run::extract_json(content).ok_or(PlanError::Format("plan is not a JSON object"))?;
    match v.get("kind").and_then(Value::as_str) {
        Some("question") => {
            let text = v
                .get("text")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|t| !t.is_empty());
            let mut missing: Vec<Field> = v
                .get("missing")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|m| m.as_str().and_then(Field::from_id))
                .collect();
            missing.extend(fields_missing_from(v.get("request")));
            missing.extend(fields_asked(v.get("questions")));
            let missing = normalise(missing);
            let extra = extra_questions(v.get("questions"));
            // The model sometimes leaves `text` out while naming what it asks; the form is
            // built from `missing` and `extra`, so the server writes the line itself.
            let text = match text {
                Some(t) => t.chars().take(2000).collect(),
                None if !missing.is_empty() || !extra.is_empty() => {
                    QUESTION_FALLBACK_TEXT.to_owned()
                }
                None => return Err(PlanError::Content("question without text")),
            };
            Ok(Plan::Ask {
                text,
                missing,
                extra,
            })
        }
        Some("plan") => {
            let request = match parse_trip_request(clean_interests(v.get("request")).as_ref(), "") {
                Ok(r) => r,
                Err(errors) => {
                    return Ok(Plan::Ask {
                        text: missing_info_question(&errors),
                        missing: fields_of(&errors),
                        extra: Vec::new(),
                    });
                }
            };
            let mut searches: Vec<Value> = Vec::new();
            for s in v
                .get("searches")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if searches.len() >= PLAN_SEARCHES_MAX {
                    break;
                }
                if let Some(args) = sanitise_search(s, &request)
                    && !searches.contains(&args)
                {
                    searches.push(args);
                }
            }
            if searches.is_empty() {
                return Err(PlanError::Content("plan without a usable search"));
            }
            Ok(Plan::Search { request, searches })
        }
        _ => Err(PlanError::Format("kind must be question or plan")),
    }
}

// ---------- progress ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Run by the server from the plan.
    Plan,
    /// Called by the model inside the loop.
    Model,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    /// Found enough places.
    Done,
    /// Found too few, so it was run once more without district and interest.
    Widened { first_found: usize },
    /// Found nothing usable.
    Empty,
}

/// One search the server ran, as the progress note shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// The arguments actually used (after widening).
    pub args: Value,
    pub origin: Origin,
    pub status: StepStatus,
    /// Places kept.
    pub found: usize,
    /// Places dropped because their ticket is over the budget per person.
    pub dropped: usize,
}

/// Places `search_places` returns without a `limit`; the same default as in `tools`.
const SEARCH_LIMIT_DEFAULT: usize = 15;

/// The `limit` a `search_places` call runs with, read and bounded as `tools` does.
fn search_limit(args: &Value) -> usize {
    args.get("limit")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(SEARCH_LIMIT_DEFAULT)
        .clamp(1, SEARCH_RESULTS_MAX)
}

/// One remembered tool result.
#[derive(Debug, Clone)]
struct Cached {
    result: Value,
    /// For `search_places`: the `limit` it ran with, and whether the store had fewer places
    /// than that (before the budget filter), so a larger `limit` would find nothing more.
    limit: usize,
    complete: bool,
}

/// The server's record of the searches of one `/agent/suggest` run, and the results of every
/// tool call so far, keyed by tool name and arguments.
#[derive(Debug, Default)]
pub struct Progress {
    budget_per_person_vnd: i64,
    /// The day of the trip request, which a search without `day` is taken to mean.
    day: String,
    pub steps: Vec<Step>,
    cache: HashMap<String, Cached>,
}

fn places_of(result: &Value) -> usize {
    result
        .get("places")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

/// The search without district and interest, or `None` when it has neither.
fn widened(args: &Value) -> Option<Value> {
    let mut wide = args.as_object()?.clone();
    let had = wide.remove("district").is_some() | wide.remove("interest").is_some();
    had.then_some(Value::Object(wide))
}

/// A short Vietnamese label of a search, for the note and the log.
fn label(args: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    for key in ["category", "district", "interest"] {
        if let Some(v) = args.get(key).and_then(Value::as_str) {
            parts.push(v.to_string());
        }
    }
    if let Some(p) = args.get("maxPriceLevel").and_then(Value::as_i64) {
        parts.push(format!("giá ≤ mức {p}"));
    }
    if parts.is_empty() {
        "mọi loại".to_string()
    } else {
        parts.join(", ")
    }
}

impl Progress {
    pub fn new(request: &TripRequest) -> Self {
        Self {
            budget_per_person_vnd: request.budget_per_person_vnd,
            day: request.day.clone(),
            ..Self::default()
        }
    }

    /// The same call, whatever order the model wrote the arguments in: a `serde_json::Map`
    /// keeps its keys sorted, so the text is canonical. A search without `day` means the day
    /// of the trip, and `limit` is left out: `cached` compares it with the one remembered.
    fn cache_key(&self, name: &str, args: &Value) -> String {
        if name == "search_places"
            && let Some(obj) = args.as_object()
        {
            let mut obj = obj.clone();
            obj.remove("limit");
            if matches!(obj.get("day"), None | Some(Value::Null)) {
                obj.insert("day".into(), json!(self.day));
            }
            return format!("{name} {}", Value::Object(obj));
        }
        format!("{name} {args}")
    }

    /// Keeps a result for a repeated call. An error is not kept: the call runs again.
    /// `found` is the number of places the store returned, before the budget filter.
    fn remember(&mut self, name: &str, args: &Value, result: &Value, found: usize) {
        if result.get("error").is_some() {
            return;
        }
        let limit = search_limit(args);
        self.cache.insert(
            self.cache_key(name, args),
            Cached {
                result: result.clone(),
                limit,
                complete: found < limit,
            },
        );
    }

    /// Drops the places of a `search_places` result whose ticket alone is over the budget per
    /// person; returns how many went.
    fn within_budget(&self, result: &mut Value) -> usize {
        let budget = self.budget_per_person_vnd;
        let Some(places) = result.get_mut("places").and_then(Value::as_array_mut) else {
            return 0;
        };
        let before = places.len();
        places.retain(|p| {
            p.get("ticketPriceVnd")
                .and_then(Value::as_i64)
                .is_none_or(|t| t <= budget)
        });
        let dropped = before - places.len();
        let count = places.len();
        if let Some(obj) = result.as_object_mut() {
            obj.insert("count".into(), json!(count));
        }
        dropped
    }

    async fn search(
        &self,
        store: &dyn PlaceStore,
        args: &Value,
    ) -> Result<(Value, usize), StoreError> {
        let mut result = run_suggest_tool(store, "search_places", args).await?;
        let dropped = self.within_budget(&mut result);
        Ok((result, dropped))
    }

    /// Runs the planned searches one after the other (each is a few ms of Postgres), widening
    /// a search that finds too few places once, and never more than `max_calls` searches in
    /// all (each counts toward the plan's tool calls, section 4.4). Returns the arguments used
    /// and the results, in plan order, and when each search (a widened one counts twice) began
    /// and ended, for the trace of section 4.10.
    pub async fn run_plan(
        &mut self,
        store: &dyn PlaceStore,
        searches: &[Value],
        max_calls: usize,
    ) -> Result<(Vec<(Value, Value)>, Vec<(Instant, Instant)>), StoreError> {
        let mut out = Vec::new();
        let mut times = Vec::new();
        let mut calls = 0;
        for planned in searches {
            if calls >= max_calls {
                break;
            }
            calls += 1;
            let began = Instant::now();
            let (mut result, mut dropped) = self.search(store, planned).await?;
            times.push((began, Instant::now()));
            let mut args = planned.clone();
            let first_found = places_of(&result);
            let mut status = StepStatus::Done;
            if first_found < PLAN_MIN_RESULTS
                && calls < max_calls
                && let Some(wide) = widened(planned)
            {
                calls += 1;
                self.remember("search_places", planned, &result, first_found + dropped);
                let began = Instant::now();
                (result, dropped) = self.search(store, &wide).await?;
                times.push((began, Instant::now()));
                args = wide;
                status = StepStatus::Widened { first_found };
            }
            let found = places_of(&result);
            if found == 0 {
                status = StepStatus::Empty;
            }
            tracing::info!(
                search = %label(&args),
                found,
                dropped,
                status = ?status,
                "plan step"
            );
            self.remember("search_places", &args, &result, found + dropped);
            self.steps.push(Step {
                args: args.clone(),
                origin: Origin::Plan,
                status,
                found,
                dropped,
            });
            out.push((args, result));
        }
        Ok((out, times))
    }

    /// The day of the trip, `YYYY-MM-DD`.
    pub fn day(&self) -> &str {
        &self.day
    }

    /// A model's `search_places` without `day` (absent or `null`) gets the trip's day, so the
    /// search that runs is the one `cache_key` names. Any other `day` is left for the argument
    /// check, which runs first (section 4.4). Other calls are left as they are.
    pub fn on_trip_day(&self, name: &str, mut args: Value) -> Value {
        if name == "search_places"
            && let Some(obj) = args.as_object_mut()
            && matches!(obj.get("day"), None | Some(Value::Null))
        {
            obj.insert("day".into(), json!(self.day));
        }
        args
    }

    /// The earlier result of the same call, marked so the model sees it is not new. A search
    /// asking for more places than the remembered one found is not the same call, unless that
    /// one already had every place there was; one asking for fewer gets only as many.
    pub fn cached(&self, name: &str, args: &Value) -> Option<Value> {
        let entry = self.cache.get(&self.cache_key(name, args))?;
        let mut hit = entry.result.clone();
        let limit = search_limit(args);
        if name == "search_places" && !entry.complete && limit > entry.limit {
            return None;
        }
        if let Some(obj) = hit.as_object_mut() {
            if name == "search_places"
                && let Some(places) = obj.get_mut("places").and_then(Value::as_array_mut)
            {
                places.truncate(limit);
                let count = places.len();
                obj.insert("count".into(), json!(count));
            }
            obj.insert("fromCache".into(), json!(true));
        }
        Some(hit)
    }

    /// Records a tool call the model made in the loop and returns the result it should read:
    /// a search is checked against the budget like a planned one and becomes a step.
    pub fn record(&mut self, name: &str, args: &Value, mut result: Value) -> Value {
        let mut returned = 0;
        if name == "search_places" && result.get("error").is_none() {
            let dropped = self.within_budget(&mut result);
            let found = places_of(&result);
            returned = found + dropped;
            self.steps.push(Step {
                args: args.clone(),
                origin: Origin::Model,
                status: if found == 0 {
                    StepStatus::Empty
                } else {
                    StepStatus::Done
                },
                found,
                dropped,
            });
        }
        self.remember(name, args, &result, returned);
        result
    }

    /// The note the model reads before each call of the loop. `tools_left` and `seconds_left`
    /// are what is left of the suggest share of the plan (section 4.4), not of the whole plan.
    pub fn note(&self, tools_left: usize, seconds_left: u64) -> String {
        let mut lines = vec!["Tiến độ (server ghi, cập nhật mỗi lượt):".to_string()];
        for s in &self.steps {
            let who = match s.origin {
                Origin::Plan => "",
                Origin::Model => "[Agent tìm thêm] ",
            };
            let mut line = format!("- {who}{}: ", label(&s.args));
            match s.status {
                StepStatus::Done => line.push_str(&format!("{} điểm ✓", s.found)),
                StepStatus::Widened { first_found } => line.push_str(&format!(
                    "chỉ {first_found} điểm, đã tìm rộng hơn (bỏ quận, sở thích): {} điểm ✓",
                    s.found
                )),
                StepStatus::Empty => line.push_str("không có điểm nào hợp"),
            }
            if s.dropped > 0 {
                line.push_str(&format!(
                    ", đã bỏ {} điểm có vé vượt mức chi mỗi người",
                    s.dropped
                ));
            }
            lines.push(line);
        }
        // With no tool call left, "call a tool when..." would contradict the last turn.
        if tools_left == 0 {
            lines.push(
                "Hết lượt gọi tool: chọn từ các kết quả trên và trả lời ngay bằng một JSON object."
                    .to_string(),
            );
            return lines.join("\n");
        }
        lines.push(format!(
            "Còn {tools_left} lượt gọi tool, khoảng {seconds_left} giây. Đó là phần của bước đề xuất; \
             kế hoạch giữ phần còn lại cho bước xếp lịch. Kết quả các lượt tìm nằm ở trên; gọi lại \
             đúng lượt tìm cũ chỉ nhận lại kết quả cũ."
        ));
        lines.push(
            "Hãy chọn từ các kết quả đó; chỉ gọi tool khi thiếu loại địa điểm người dùng muốn. \
             Trả lời theo đúng định dạng JSON đã nêu."
                .to_string(),
        );
        lines.join("\n")
    }
}

/// The planned searches written as one assistant turn of `search_places` calls with their
/// results, the shape the loop's model already reads. The note follows in the loop.
pub fn seed_messages(request: &TripRequest, ran: &[(Value, Value)]) -> Vec<Message> {
    let calls: Vec<ToolCall> = ran
        .iter()
        .enumerate()
        .map(|(i, (args, _))| ToolCall {
            id: format!("plan_{i}"),
            name: "search_places".into(),
            arguments: args.to_string(),
        })
        .collect();
    let mut out = vec![Message::Assistant {
        content: Some(format!(
            "Kế hoạch: yêu cầu chuyến đi là {}. Tìm sẵn các loại địa điểm hợp yêu cầu.",
            json!(request)
        )),
        tool_calls: calls.clone(),
    }];
    for (call, (_, result)) in calls.iter().zip(ran) {
        out.push(Message::Tool {
            call_id: call.id.clone(),
            content: result.to_string(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(searches: Value) -> String {
        json!({
            "kind": "plan",
            "request": {
                "day": "2026-12-05", "start": "09:00", "end": "21:00", "people": 4,
                "budgetPerPersonVnd": 500000, "interests": ["bảo tàng"]
            },
            "searches": searches,
        })
        .to_string()
    }

    fn date(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn a_question_needs_text() {
        assert_eq!(
            parse_plan(r#"{"kind":"question","text":"Mấy người?"}"#),
            Ok(Plan::Ask {
                text: "Mấy người?".into(),
                missing: vec![],
                extra: vec![],
            })
        );
        assert_eq!(
            parse_plan(
                r#"{"kind":"question","text":"Mấy người?","missing":["people","weather","day","people"]}"#
            ),
            Ok(Plan::Ask {
                text: "Mấy người?".into(),
                missing: vec![Field::Day, Field::People],
                extra: vec![],
            })
        );
        assert!(parse_plan(r#"{"kind":"question","text":"  "}"#).is_err());
        assert!(parse_plan("không phải JSON").is_err());
        assert!(parse_plan(r#"{"kind":"other"}"#).is_err());
    }

    #[test]
    fn searches_keep_known_filters_and_the_day_of_the_request() {
        let Ok(Plan::Search { searches, .. }) = parse_plan(&plan(json!([{
            "category": "museum", "district": " Quận 1 ", "interest": "history",
            "maxPriceLevel": 9, "day": "2030-01-01", "openFrom": "00:00", "extra": 1
        }]))) else {
            panic!("plan expected");
        };
        assert_eq!(
            searches,
            vec![json!({
                "category": "museum", "district": "Quận 1", "interest": "history",
                "day": "2026-12-05", "limit": PLAN_RESULTS_PER_SEARCH
            })]
        );
    }

    #[test]
    fn unknown_categories_and_duplicates_go_and_at_most_four_stay() {
        let Ok(Plan::Search { searches, .. }) = parse_plan(&plan(json!([
            { "category": "spaceport" }, { "category": "cafe" }, { "category": "cafe" },
            { "category": "museum" }, { "category": "market" }, { "category": "park_nature" },
            { "category": "nightlife" }
        ]))) else {
            panic!("plan expected");
        };
        let cats: Vec<&str> = searches
            .iter()
            .map(|s| s["category"].as_str().unwrap())
            .collect();
        assert_eq!(cats, vec!["cafe", "museum", "market", "park_nature"]);
    }

    #[test]
    fn a_plan_without_a_usable_search_is_unusable() {
        assert!(parse_plan(&plan(json!([{ "category": "spaceport" }]))).is_err());
    }

    #[test]
    fn a_plan_with_a_bad_request_asks_for_every_field_at_once() {
        let Ok(Plan::Ask {
            text,
            missing,
            extra,
        }) = parse_plan(r#"{"kind":"plan","request":{},"searches":[{"category":"cafe"}]}"#)
        else {
            panic!("a question expected");
        };
        assert_eq!(missing, ALL_FIELDS.to_vec());
        assert!(extra.is_empty());
        assert!(text.contains("số người"), "{text}");

        let Ok(Plan::Ask { missing, .. }) = parse_plan(
            r#"{"kind":"plan","searches":[{"category":"cafe"}],"request":
                {"day":"2026-12-05","start":"09:00","end":"21:00","budgetPerPersonVnd":500000}}"#,
        ) else {
            panic!("a question expected");
        };
        assert_eq!(missing, vec![Field::People]);
    }

    #[test]
    fn day_options_are_one_per_date_and_next_means_after_today() {
        // Friday: tomorrow is Saturday, so "next Saturday" goes.
        assert_eq!(
            core_question(Field::Day, date("2026-12-04")).options,
            vec![
                "Hôm nay (2026-12-04)",
                "Ngày mai (2026-12-05)",
                "Chủ nhật tới (2026-12-06)"
            ]
        );
        // Saturday: next Saturday is a week away, tomorrow is Sunday.
        assert_eq!(
            core_question(Field::Day, date("2026-12-05")).options,
            vec![
                "Hôm nay (2026-12-05)",
                "Ngày mai (2026-12-06)",
                "Thứ Bảy tới (2026-12-12)"
            ]
        );
        assert_eq!(
            core_question(Field::Day, date("2026-12-02")).options,
            vec![
                "Hôm nay (2026-12-02)",
                "Ngày mai (2026-12-03)",
                "Thứ Bảy tới (2026-12-05)",
                "Chủ nhật tới (2026-12-06)"
            ]
        );
    }

    #[test]
    fn fields_of_maps_pointers_like_the_missing_info_question() {
        let err = |p: &str| json!({ "pointer": p, "detail": "x" });
        assert_eq!(fields_of(&[err("")]), ALL_FIELDS.to_vec());
        assert_eq!(fields_of(&[err("/end")]), vec![Field::Time]);
        assert_eq!(fields_of(&[err("/start"), err("/end")]), vec![Field::Time]);
        assert_eq!(
            fields_of(&[err("/budgetPerPersonVnd"), err("/day")]),
            vec![Field::Day, Field::Budget]
        );
        assert_eq!(fields_of(&[err("/somethingElse")]), ALL_FIELDS.to_vec());
    }

    #[test]
    fn dirty_interests_are_cleaned_and_the_request_stays_valid() {
        let Ok(Plan::Search { request, .. }) = parse_plan(
            &json!({
                "kind": "plan",
                "request": {
                    "day": "2026-12-05", "start": "09:00", "end": "21:00", "people": 4,
                    "budgetPerPersonVnd": 500000,
                    "interests": [7, "", "a".repeat(41), "bảo tàng", null]
                },
                "searches": [{ "category": "museum" }],
            })
            .to_string(),
        ) else {
            panic!("plan expected");
        };
        assert_eq!(request.interests, vec!["bảo tàng".to_string()]);
    }

    #[test]
    fn extra_questions_are_bounded() {
        let long = format!("{}😀", "a".repeat(39));
        let extra = extra_questions(Some(&json!([
            { "options": ["x"] },
            {
                "text": format!("  {}  ", "b".repeat(130)),
                "options": [" ", "x", "x", long, "c", "d", "e", "f", "g", "h"],
                "multiple": true
            },
            { "text": "Thích gì?" }
        ])));
        assert_eq!(extra.len(), 2);
        assert_eq!(extra[0].id, "q1");
        assert_eq!(extra[0].text, "b".repeat(QUESTION_LEN_MAX));
        assert_eq!(
            extra[0].options,
            vec!["x", "a".repeat(39).as_str(), "c", "d", "e", "f"]
        );
        assert!(extra[0].multiple);
        assert_eq!(extra[1].id, "q2");
        assert!(extra[1].options.is_empty());
        assert!(!extra[1].multiple);
    }

    #[test]
    fn build_questions_puts_missing_fields_first_and_keeps_four() {
        let extra = extra_questions(Some(&json!([
            { "text": "Một?" }, { "text": "Hai?" }, { "text": "Ba?" }
        ])));
        let ids: Vec<String> =
            build_questions(&[Field::Budget, Field::Day], extra, date("2026-12-04"))
                .into_iter()
                .map(|q| q.id)
                .collect();
        assert_eq!(ids, vec!["day", "budget", "q1", "q2"]);
    }

    #[test]
    fn the_cache_key_ignores_argument_order() {
        let progress = Progress::default();
        let a: Value = serde_json::from_str(r#"{"category":"cafe","day":"2026-12-05"}"#).unwrap();
        let b: Value = serde_json::from_str(r#"{"day":"2026-12-05","category":"cafe"}"#).unwrap();
        assert_eq!(
            progress.cache_key("search_places", &a),
            progress.cache_key("search_places", &b)
        );
    }

    #[test]
    fn the_note_lists_each_step_and_what_is_left() {
        let progress = Progress {
            budget_per_person_vnd: 500_000,
            day: "2026-12-05".into(),
            steps: vec![
                Step {
                    args: json!({ "category": "museum" }),
                    origin: Origin::Plan,
                    status: StepStatus::Widened { first_found: 1 },
                    found: 6,
                    dropped: 1,
                },
                Step {
                    args: json!({ "category": "cafe", "district": "Quận 1" }),
                    origin: Origin::Model,
                    status: StepStatus::Empty,
                    found: 0,
                    dropped: 0,
                },
            ],
            cache: HashMap::new(),
        };
        let note = progress.note(9, 70);
        assert!(note.contains(
            "- museum: chỉ 1 điểm, đã tìm rộng hơn (bỏ quận, sở thích): 6 điểm ✓, đã bỏ 1 điểm"
        ));
        assert!(note.contains("- [Agent tìm thêm] cafe, Quận 1: không có điểm nào hợp"));
        assert!(note.contains("Còn 9 lượt gọi tool, khoảng 70 giây."));
    }

    fn question(extra: Value) -> Result<Plan, PlanError> {
        let mut v = json!({ "kind": "question", "text": "Bạn đi thế nào?" });
        if let (Some(obj), Some(more)) = (v.as_object_mut(), extra.as_object()) {
            obj.extend(more.clone());
        }
        parse_plan(&v.to_string())
    }

    fn missing_of(plan: Result<Plan, PlanError>) -> Vec<Field> {
        match plan {
            Ok(Plan::Ask { missing, .. }) => missing,
            other => panic!("a question expected: {other:?}"),
        }
    }

    #[test]
    fn a_question_about_a_required_field_becomes_the_servers() {
        let Ok(Plan::Ask { missing, extra, .. }) = question(json!({
            "missing": ["day"],
            "questions": [
                { "about": "people", "text": "Mấy người?", "options": ["100 người"] },
                { "text": "Thích gì?" },
                { "about": "weather", "text": "Ăn gì?" },
                { "about": "other", "text": "Đi xa không?" }
            ]
        })) else {
            panic!("a question expected");
        };
        assert_eq!(missing, vec![Field::Day, Field::People]);
        let texts: Vec<&str> = extra.iter().map(|q| q.text.as_str()).collect();
        assert_eq!(texts, vec!["Thích gì?", "Ăn gì?", "Đi xa không?"]);
        let ids: Vec<&str> = extra.iter().map(|q| q.id.as_str()).collect();
        assert_eq!(ids, vec!["q1", "q2", "q3"]);
    }

    #[test]
    fn an_untagged_question_about_a_required_field_becomes_the_servers() {
        let Ok(Plan::Ask { missing, extra, .. }) = question(json!({
            "questions": [
                { "text": "Mỗi người chi bao nhiêu?", "options": ["5đ"] },
                { "about": "other", "text": "Nhóm đi MẤY NGƯỜI?" },
                { "text": "Bạn muốn bắt đầu ở quận nào?" }
            ]
        })) else {
            panic!("a question expected");
        };
        assert_eq!(missing, vec![Field::People, Field::Budget]);
        let texts: Vec<&str> = extra.iter().map(|q| q.text.as_str()).collect();
        assert_eq!(texts, vec!["Bạn muốn bắt đầu ở quận nào?"]);
    }

    #[test]
    fn a_question_without_text_keeps_its_form_and_gets_the_servers_line() {
        let Ok(Plan::Ask { text, missing, .. }) =
            parse_plan(&json!({ "kind": "question", "missing": ["day", "people"] }).to_string())
        else {
            panic!("a question expected");
        };
        assert_eq!(text, QUESTION_FALLBACK_TEXT);
        assert_eq!(missing, vec![Field::Day, Field::People]);
        // Nothing to ask and nothing to say: still unusable.
        assert_eq!(
            parse_plan(&json!({ "kind": "question", "text": " " }).to_string()).unwrap_err(),
            PlanError::Content("question without text")
        );
    }

    #[test]
    fn a_partial_request_adds_the_fields_it_lacks() {
        let partial = json!({
            "day": "2026-12-05", "start": "09:00", "end": "18:00",
            "budgetPerPersonVnd": 500000, "interests": [7]
        });
        assert_eq!(
            missing_of(question(json!({ "missing": [], "request": partial }))),
            vec![Field::People]
        );
        assert_eq!(
            missing_of(question(
                json!({ "missing": ["budget"], "request": { "day": "2026-12-05" } })
            )),
            vec![Field::Time, Field::People, Field::Budget]
        );
        assert!(missing_of(question(json!({ "missing": [], "request": {} }))).is_empty());
        assert!(
            missing_of(question(json!({
                "missing": [],
                "request": { "day": null, "people": null, "interests": ["x"] }
            })))
            .is_empty()
        );
        assert!(missing_of(question(json!({ "request": "mai" }))).is_empty());
        assert_eq!(
            missing_of(question(json!({ "missing": ["time"] }))),
            vec![Field::Time]
        );
    }

    fn found(n: usize) -> Value {
        let places: Vec<Value> = (0..n)
            .map(|i| json!({ "placeId": format!("p{i:03}") }))
            .collect();
        json!({ "count": n, "places": places })
    }

    fn progress_on(day: &str) -> Progress {
        Progress {
            budget_per_person_vnd: 500_000,
            day: day.into(),
            ..Progress::default()
        }
    }

    #[test]
    fn a_search_without_day_means_the_day_of_the_trip_and_limit_is_not_in_the_key() {
        let p = progress_on("2026-12-05");
        let key = |args: Value| p.cache_key("search_places", &args);
        assert_eq!(
            key(json!({ "category": "cafe" })),
            key(json!({ "category": "cafe", "day": "2026-12-05", "limit": 8 }))
        );
        assert_eq!(
            key(json!({ "category": "cafe", "day": null })),
            key(json!({ "category": "cafe" }))
        );
        assert_ne!(
            key(json!({ "category": "cafe" })),
            key(json!({ "category": "cafe", "day": "2026-12-06" }))
        );
        // Other tools keep their arguments whole.
        assert_ne!(
            p.cache_key("get_menu", &json!({ "placeId": "p001" })),
            p.cache_key("get_menu", &json!({ "placeId": "p001", "limit": 8 }))
        );
    }

    #[test]
    fn a_model_search_without_a_day_is_given_the_trip_day() {
        let p = progress_on("2026-12-05");
        for args in [
            json!({ "category": "cafe" }),
            json!({ "category": "cafe", "day": null }),
        ] {
            assert_eq!(
                p.on_trip_day("search_places", args),
                json!({ "category": "cafe", "day": "2026-12-05" })
            );
        }
        let other_day = json!({ "category": "cafe", "day": "2026-12-06" });
        assert_eq!(p.on_trip_day("search_places", other_day.clone()), other_day);
        let menu = json!({ "placeId": "p001" });
        assert_eq!(p.on_trip_day("get_menu", menu.clone()), menu);
    }

    #[test]
    fn a_larger_limit_hits_only_a_search_that_found_every_place() {
        let mut p = progress_on("2026-12-05");
        let full = json!({ "category": "cafe", "limit": 8 });
        p.record("search_places", &full, found(8));
        assert!(
            p.cached("search_places", &json!({ "category": "cafe" }))
                .is_none()
        );
        assert!(
            p.cached("search_places", &json!({ "category": "cafe", "limit": 15 }))
                .is_none()
        );
        assert!(p.cached("search_places", &full).is_some());
        let fewer = p
            .cached("search_places", &json!({ "category": "cafe", "limit": 3 }))
            .expect("fewer places than were found is the same search");
        assert_eq!(fewer["places"].as_array().map(Vec::len), Some(3));
        assert_eq!(fewer["count"], 3);

        let mut p = progress_on("2026-12-05");
        p.record(
            "search_places",
            &json!({ "category": "museum", "limit": 8 }),
            found(7),
        );
        let hit = p
            .cached(
                "search_places",
                &json!({ "category": "museum", "limit": 15 }),
            )
            .expect("every museum was found already");
        assert_eq!(hit["fromCache"], true);
        assert_eq!(hit["count"], 7);
    }

    #[test]
    fn an_error_result_is_not_remembered() {
        let mut p = progress_on("2026-12-05");
        let args = json!({ "placeId": "p999" });
        p.record("get_menu", &args, json!({ "error": "không có điểm này" }));
        assert!(p.cached("get_menu", &args).is_none());
        p.record(
            "search_places",
            &json!({ "category": "spaceport" }),
            json!({ "error": "x" }),
        );
        assert!(
            p.cached("search_places", &json!({ "category": "spaceport" }))
                .is_none()
        );
        p.record("get_menu", &args, json!({ "items": [] }));
        assert!(p.cached("get_menu", &args).is_some());
    }

    #[test]
    fn the_last_note_does_not_offer_a_tool() {
        let note = progress_on("2026-12-05").note(0, 20);
        assert!(note.contains("Hết lượt gọi tool"), "{note}");
        assert!(!note.contains("chỉ gọi tool khi"), "{note}");
        assert!(!note.contains("Còn 0 lượt"), "{note}");
    }

    #[test]
    fn format_errors_and_content_errors_are_told_apart() {
        assert!(matches!(
            parse_plan("Mình sẽ tìm bảo tàng cho bạn."),
            Err(PlanError::Format(_))
        ));
        assert!(matches!(
            parse_plan(r#"{"kind":"candidates"}"#),
            Err(PlanError::Format(_))
        ));
        assert!(matches!(
            parse_plan(r#"{"kind":"question","text":" "}"#),
            Err(PlanError::Content(_))
        ));
        assert!(matches!(
            parse_plan(&plan(json!([{ "category": "spaceport" }]))),
            Err(PlanError::Content(_))
        ));
    }

    #[test]
    fn the_plan_call_ends_with_the_format_and_the_reminder_says_why() {
        let lines = [ChatLine {
            role: Speaker::User,
            text: "Đi bảo tàng".into(),
        }];
        let messages = plan_messages("prompt".into(), &lines);
        assert!(
            matches!(messages.last(), Some(Message::User(t)) if t.contains("CHỈ bằng một JSON object"))
        );
        assert!(plan_reminder("plan is not a JSON object").contains("plan is not a JSON object"));
    }
}
