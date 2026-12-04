//! The planning step of `/agent/suggest`, run once before the tool loop of `agent::run`.
//!
//! One model call without tools turns the conversation into a plan: either a question (some
//! trip information is missing) or the trip request plus a few searches. The server checks the
//! plan like any other model output and runs the searches itself, checking each one in code:
//! too few places widens the search once, places whose ticket is over the budget per person
//! are dropped. The results reach the loop as if the model had called `search_places`.
//!
//! `Progress` is the server's record of those searches and of the ones the model adds in the
//! loop. Before each model call the loop writes it as one short note, so the model reads what
//! is done instead of working it out from the whole history; a call repeated with the same
//! arguments gets the earlier result back without running or counting again. A plan that
//! cannot be used is skipped, and the loop runs as it would without a planner.

use std::collections::HashMap;

use chrono::NaiveDate;
use serde_json::{Map, Value, json};

use super::{
    llm::{Message, ToolCall},
    model::{ChatLine, Speaker, TripRequest, parse_trip_request},
    store::{PlaceStore, StoreError},
    tools::{CATEGORIES, INTERESTS, run_suggest_tool},
};

/// Searches one plan may ask for; each one is a tool call of section 4.4.
pub const PLAN_SEARCHES_MAX: usize = 4;
/// Places each planned search returns: 4 searches of 8 keep the loop's context small.
pub const PLAN_RESULTS_PER_SEARCH: usize = 8;
/// A planned search with fewer places than this is run once more without district and
/// interest.
pub const PLAN_MIN_RESULTS: usize = 3;

/// What the planner decided, after the server checked it.
#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// Information is missing: ask the user, no tool runs.
    Ask(String),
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
Đủ thông tin thì trả dạng plan với 1–{max} lượt tìm, mỗi lượt một loại địa điểm hợp với sở thích. \
category thuộc: {categories}. interest (tuỳ chọn) thuộc: {interests}. \
district (tuỳ chọn) là một phần tên quận, vd \"Quận 1\". maxPriceLevel (tuỳ chọn) 1–4.\n\
Trả lời CHỈ là một JSON object, không thêm chữ nào khác, theo một trong hai dạng:\n\
{{\"kind\":\"question\",\"text\":\"<câu hỏi tiếng Việt>\"}}\n\
{{\"kind\":\"plan\",\"request\":{{\"day\":\"YYYY-MM-DD\",\"start\":\"HH:MM\",\"end\":\"HH:MM\",\"people\":4,\
\"budgetPerPersonVnd\":500000,\"interests\":[\"bảo tàng\"]}},\
\"searches\":[{{\"category\":\"museum\"}},{{\"category\":\"cafe\",\"district\":\"Quận 1\"}}]}}",
        max = PLAN_SEARCHES_MAX,
        categories = CATEGORIES.join(", "),
        interests = INTERESTS.join(", "),
    )
}

/// The planning call's messages: its own system prompt, then the conversation.
pub fn plan_messages(prompt: String, lines: &[ChatLine]) -> Vec<Message> {
    let mut messages = vec![Message::System(prompt)];
    messages.extend(lines.iter().map(|l| match l.role {
        Speaker::User => Message::User(l.text.clone()),
        Speaker::Assistant => Message::Assistant {
            content: Some(l.text.clone()),
            tool_calls: Vec::new(),
        },
    }));
    messages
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

/// The planner's answer, checked. `Err` means the plan is unusable and the loop runs alone.
pub fn parse_plan(content: &str) -> Result<Plan, &'static str> {
    let v = super::run::extract_json(content).ok_or("plan is not a JSON object")?;
    match v.get("kind").and_then(Value::as_str) {
        Some("question") => v
            .get("text")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(|t| Plan::Ask(t.chars().take(2000).collect()))
            .ok_or("question without text"),
        Some("plan") => {
            let request = parse_trip_request(v.get("request"), "").map_err(|_| "bad request")?;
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
                return Err("plan without a usable search");
            }
            Ok(Plan::Search { request, searches })
        }
        _ => Err("kind must be question or plan"),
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

/// The server's record of the searches of one `/agent/suggest` run, and the results of every
/// tool call so far, keyed by tool name and arguments.
#[derive(Debug, Default)]
pub struct Progress {
    budget_per_person_vnd: i64,
    pub steps: Vec<Step>,
    cache: HashMap<String, Value>,
}

/// The same tool with the same arguments, whatever order the model wrote them in: a
/// `serde_json::Map` keeps its keys sorted, so the text is canonical.
fn cache_key(name: &str, args: &Value) -> String {
    format!("{name} {args}")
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
            ..Self::default()
        }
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
    /// a search that finds too few places once. Returns the arguments used and the results,
    /// in plan order.
    pub async fn run_plan(
        &mut self,
        store: &dyn PlaceStore,
        searches: &[Value],
    ) -> Result<Vec<(Value, Value)>, StoreError> {
        let mut out = Vec::new();
        for planned in searches {
            let (mut result, mut dropped) = self.search(store, planned).await?;
            let mut args = planned.clone();
            let first_found = places_of(&result);
            let mut status = StepStatus::Done;
            if first_found < PLAN_MIN_RESULTS
                && let Some(wide) = widened(planned)
            {
                self.cache
                    .insert(cache_key("search_places", planned), result.clone());
                (result, dropped) = self.search(store, &wide).await?;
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
            self.cache
                .insert(cache_key("search_places", &args), result.clone());
            self.steps.push(Step {
                args: args.clone(),
                origin: Origin::Plan,
                status,
                found,
                dropped,
            });
            out.push((args, result));
        }
        Ok(out)
    }

    /// The earlier result of the same call, marked so the model sees it is not new.
    pub fn cached(&self, name: &str, args: &Value) -> Option<Value> {
        let mut hit = self.cache.get(&cache_key(name, args))?.clone();
        if let Some(obj) = hit.as_object_mut() {
            obj.insert("fromCache".into(), json!(true));
        }
        Some(hit)
    }

    /// Records a tool call the model made in the loop and returns the result it should read:
    /// a search is checked against the budget like a planned one and becomes a step.
    pub fn record(&mut self, name: &str, args: &Value, mut result: Value) -> Value {
        if name == "search_places" && result.get("error").is_none() {
            let dropped = self.within_budget(&mut result);
            let found = places_of(&result);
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
        self.cache.insert(cache_key(name, args), result.clone());
        result
    }

    /// The note the model reads before each call of the loop.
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
        lines.push(format!(
            "Còn {tools_left} lượt gọi tool, khoảng {seconds_left} giây. Kết quả các lượt tìm nằm ở \
             trên; gọi lại đúng lượt tìm cũ chỉ nhận lại kết quả cũ."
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

    #[test]
    fn a_question_needs_text() {
        assert_eq!(
            parse_plan(r#"{"kind":"question","text":"Mấy người?"}"#),
            Ok(Plan::Ask("Mấy người?".into()))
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
    fn a_plan_without_a_usable_search_or_with_a_bad_request_is_unusable() {
        assert!(parse_plan(&plan(json!([{ "category": "spaceport" }]))).is_err());
        assert!(
            parse_plan(r#"{"kind":"plan","request":{},"searches":[{"category":"cafe"}]}"#).is_err()
        );
    }

    #[test]
    fn the_cache_key_ignores_argument_order() {
        let a: Value = serde_json::from_str(r#"{"category":"cafe","day":"2026-12-05"}"#).unwrap();
        let b: Value = serde_json::from_str(r#"{"day":"2026-12-05","category":"cafe"}"#).unwrap();
        assert_eq!(
            cache_key("search_places", &a),
            cache_key("search_places", &b)
        );
    }

    #[test]
    fn the_note_lists_each_step_and_what_is_left() {
        let progress = Progress {
            budget_per_person_vnd: 500_000,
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
}
