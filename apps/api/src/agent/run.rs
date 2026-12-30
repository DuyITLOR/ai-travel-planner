//! The agent loop of docs/contract/agent.md section 4.4: the model calls tools until it gives a
//! final JSON answer, within 12 tool calls and 90 seconds per plan, shared by its
//! `/agent/suggest` turns (at most 7 calls and 65 s in all) and its `/agent/schedule` turns
//! (the rest; with too little left the server builds the schedule by code); `/agent/schedule`
//! repairs at most 2 rounds while the rules of section 4.5 still find violations. Whatever the
//! model says, the server builds the reply: names, prices and amounts come from the data, and
//! the rules run a last time on the schedule returned.

use std::{cmp::Reverse, collections::HashSet, time::Duration};

use chrono::{Datelike, NaiveDate};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{
    llm::{ChatModel, Message, ModelError, Reply, ToolCall, ToolChoice},
    model::{
        CANDIDATES_MAX, CANDIDATES_MIN, CandidateView, ChatLine, Place, PlaceData, REASON_LEN_MAX,
        ScheduleReply, Speaker, SuggestReply, TripRequest, is_place_id, parse_trip_request,
        truncate_utf16, vnd, weekday_key,
    },
    planner::{
        Plan, PlanError, Progress, StepStatus, build_questions, missing_info_question, parse_plan,
        plan_messages, plan_prompt, plan_reminder, seed_messages,
    },
    quality::{Meal, is_eatery, meals_of},
    store::{LOOKUP_IDS_MAX, PlaceQuery, PlaceStore, StoreError},
    tools::{
        Briefing, ScheduleContext, check_suggest_args, parse_draft, run_suggest_tool_with,
        schedule_specs, suggest_specs,
    },
    trace::{
        LIMIT_DEADLINE, LIMIT_PLAN_SPENT, LIMIT_REPAIRS, LIMIT_SERVER_SCHEDULE, LIMIT_TOOL_CALLS,
        ToolStep, Trace,
    },
    validator::{Checked, DraftItem, DraftStop, RAIN_LIMIT_PERCENT, within_opening_hours},
};
use crate::{
    itineraries::model::{TripLimits, tighten_to_trip},
    trips::model::Trip,
};

/// Section 4.4: tool calls of one plan, whoever starts them (the planner's searches and the
/// schedule's seeded calls count), shared by its `/agent/suggest` and `/agent/schedule` turns.
pub const MAX_TOOL_CALLS: usize = 12;
/// Section 4.4: agent time of one plan, shared by its two turns.
pub const DEADLINE: Duration = Duration::from_secs(90);
/// Section 4.4: repair rounds of `/agent/schedule`.
pub const REPAIR_ROUNDS: usize = 2;
/// Section 4.4 "Phần của lượt 4.1": tool calls the `/agent/suggest` turns of one plan share.
pub const SUGGEST_TOOL_CALLS: usize = 7;
/// What every plan keeps for its `/agent/schedule` turn: 3 seeded calls, then `compute_cost` and
/// `validate_plan`.
pub const SCHEDULE_RESERVED_CALLS: usize = MAX_TOOL_CALLS - SUGGEST_TOOL_CALLS;
/// The suggest turns share 13/18 of the plan's time (65 of 90 s); 5/18 (25 s) are kept for the
/// schedule turn, which opens with seeded calls that take next to no time (section 4.4).
const SUGGEST_TIME_EIGHTEENTHS: u32 = 13;
/// A schedule turn with less than 1/18 of the plan's time (5 of 90 s) does not ask the model.
const MODEL_TIME_SHARE: u32 = 18;
/// What a turn may still use of its plan's limits (section 4.4): 12 tool calls and 90 s minus
/// what the plan's earlier turns stored on their messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub tool_calls: usize,
    pub time: Duration,
    /// The plan's whole time (90 s outside tests), which the shares are fractions of.
    pub plan: Duration,
}

impl Budget {
    /// The whole plan: 12 tool calls and `time` (90 s outside tests).
    pub fn full(time: Duration) -> Self {
        Self {
            tool_calls: MAX_TOOL_CALLS,
            time,
            plan: time,
        }
    }

    /// What a `/agent/suggest` turn may use (section 4.4 "Phần của lượt 4.1"): what is left
    /// minus the 5 calls and 5/18 of the time every plan keeps for its schedule turn.
    pub fn for_suggest(self) -> Self {
        let kept = self.plan - self.plan * SUGGEST_TIME_EIGHTEENTHS / 18;
        Self {
            tool_calls: self.tool_calls.saturating_sub(SCHEDULE_RESERVED_CALLS),
            time: self.time.saturating_sub(kept),
            plan: self.plan,
        }
    }

    /// Section 4.4 "Lượt 4.1 không còn phần nào": a suggest share (`for_suggest`) without a tool
    /// call or with less than 1/18 of the plan's time left; the model is not asked.
    pub fn suggest_share_spent(self) -> bool {
        self.too_little_for_the_model()
    }

    /// Section 4.4 "Lịch server tự xếp": too little is left to ask the model for a schedule.
    pub fn too_little_for_the_model(self) -> bool {
        self.tool_calls == 0 || self.time < self.plan / MODEL_TIME_SHARE
    }

    /// What is left of a plan with `time` in all after its turns used `tool_calls` and
    /// `seconds` together.
    pub fn left_after(time: Duration, tool_calls: u64, seconds: f64) -> Self {
        let used = usize::try_from(tool_calls).unwrap_or(usize::MAX);
        let spent = Duration::try_from_secs_f64(seconds).unwrap_or(if seconds > 0.0 {
            Duration::MAX
        } else {
            Duration::ZERO
        });
        Self {
            tool_calls: MAX_TOOL_CALLS.saturating_sub(used),
            time: time.saturating_sub(spent),
            plan: time,
        }
    }
}

/// Seconds of agent time as section 4.1 `seconds` stores them: rounded up to the millisecond.
pub fn seconds_used(elapsed: Duration) -> f64 {
    (elapsed.as_secs_f64() * 1000.0).ceil() / 1000.0
}

/// Section 4.4: the warning of a suggest turn that used the suggest share of 7 tool calls.
const SUGGEST_CALLS_WARNING: &str = "Agent đã dùng hết 7 lượt gọi tool của bước đề xuất (5 lượt còn lại để xếp lịch) nên phải trả lời ngay; đây là các điểm đã có.";
/// Section 4.1: the warning of a suggest turn its share of the time ended (the contract's text).
const SUGGEST_DEADLINE_WARNING: &str = "Agent đã hết 65 giây của bước đề xuất trước khi chọn xong; đây là các điểm server lấy từ những lượt tìm đã chạy.";
/// Section 4.4 "Lượt 4.1 không còn phần nào": the fixed reply of a suggest turn whose share is
/// spent at its start; it ends the plan.
const PLAN_SPENT_TEXT: &str = "Agent đã dùng hết lượt gọi tool và thời gian dành cho kế hoạch này nên chưa trả lời tiếp được. Bạn gửi lại yêu cầu chuyến đi (ngày, giờ, số người, mức chi mỗi người) để bắt đầu một kế hoạch mới nhé.";
/// Section 4.4 "Lịch server tự xếp": the warning of a schedule the server built by code.
const SERVER_SCHEDULE_WARNING: &str = "Kế hoạch không còn đủ lượt gọi tool hay thời gian (12 lần, 90 giây) cho Agent; đây là lịch server tự xếp từ các điểm bạn chọn.";

/// Section 2 `agent-failed`: one reminder after an answer that is not the JSON asked for.
const REPROMPTS: usize = 1;
/// The gateway's own timeout is a little longer than the deadline, so the deadline decides.
const GATEWAY_GRACE: Duration = Duration::from_secs(1);
/// Stands in for a candidate `reason` with a digit: the model's numbers (prices, hours) may be
/// wrong next to the price the server shows, so none of them reaches the client.
pub const NEUTRAL_REASON: &str = "Hợp với yêu cầu của bạn.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentError {
    /// `503 agent-unavailable`.
    Unavailable(String),
    /// `502 agent-failed`.
    Failed(String),
    /// The data store failed while a tool ran.
    Store(StoreError),
}

/// A turn that ended without an answer, with what it used of the plan's limits: the `error`
/// message stores both, and they count toward the plan (section 4.1, 4.4).
#[derive(Debug, Clone, PartialEq)]
pub struct TurnFailure {
    pub error: AgentError,
    pub tool_calls: usize,
    pub seconds: f64,
    /// Section 4.7 `error`: the repair rounds and blocked violations before the failure, as in
    /// ScheduleReply; a `/agent/suggest` turn has none.
    pub repair_rounds: usize,
    pub violations_blocked: Vec<&'static str>,
}

impl From<StoreError> for AgentError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

/// What one run did, for the log (section 4.4; the proposal's "how do we know it is wrong").
#[derive(Debug, Default)]
struct Stats {
    tool_calls: usize,
    repair_rounds: usize,
    /// The rules of the drafts sent back for repair, in order (section 3 `violationsBlocked`).
    violations_blocked: Vec<&'static str>,
    violations: Vec<&'static str>,
    model_calls: usize,
    /// Repeated tool calls answered from `Progress` without running; each still counts.
    cached_calls: usize,
    /// What the planning step of `/agent/suggest` did; empty when it did not run.
    plan: &'static str,
    /// Searches the server ran for the plan, a widened one twice; already in `tool_calls`.
    plan_searches: usize,
    /// Format reminders the planning step needed (section 4.4: at most one).
    plan_reprompts: usize,
    /// The largest `prompt_tokens + completion_tokens` of the run's model calls; `None` while
    /// no call reported usage (section 4.1 `context`).
    max_context: Option<u64>,
    /// Each step of the run (section 4.10); a fresh one unless the route passes its own.
    trace: Trace,
}

fn log_run(endpoint: &str, stats: &Stats, started: Instant, outcome: &'static str) {
    stats.trace.set_outcome(outcome);
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    tracing::info!(
        endpoint,
        tool_calls = stats.tool_calls,
        repair_rounds = stats.repair_rounds,
        model_calls = stats.model_calls,
        cached_calls = stats.cached_calls,
        plan = stats.plan,
        plan_searches = stats.plan_searches,
        plan_reprompts = stats.plan_reprompts,
        max_context = ?stats.max_context,
        violations_blocked = ?stats.violations_blocked,
        violations = ?stats.violations,
        elapsed_ms,
        outcome,
        "agent run"
    );
}

/// One model call, bounded by the deadline, its usage kept in `stats`. `Ok(None)` means the
/// deadline passed.
async fn ask(
    model: &dyn ChatModel,
    messages: &[Message],
    tools: &[Value],
    choice: ToolChoice,
    deadline: Instant,
    stats: &mut Stats,
) -> Result<Option<Reply>, AgentError> {
    let started = Instant::now();
    let remaining = deadline.saturating_duration_since(started);
    if remaining.is_zero() {
        return Ok(None);
    }
    let result = tokio::time::timeout_at(
        deadline,
        model.complete(messages, tools, choice, remaining + GATEWAY_GRACE),
    )
    .await;
    // One line per call, so a slow run shows which call was slow.
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let (outcome, tool_calls) = match &result {
        Err(_) => ("deadline", 0),
        Ok(Ok(r)) if !r.tool_calls.is_empty() => ("tool-calls", r.tool_calls.len()),
        Ok(Ok(_)) => ("text", 0),
        Ok(Err(_)) => ("error", 0),
    };
    let usage = match &result {
        Ok(Ok(r)) => r.usage.clone(),
        _ => None,
    };
    if let Some(u) = &usage {
        stats.max_context = Some(stats.max_context.map_or(u.total(), |m| m.max(u.total())));
    }
    tracing::info!(
        messages = messages.len(),
        elapsed_ms,
        outcome,
        tool_calls,
        prompt_tokens = usage.as_ref().map(|u| u.prompt_tokens),
        completion_tokens = usage.as_ref().map(|u| u.completion_tokens),
        "model call"
    );
    stats.trace.model_call(started, outcome, usage.as_ref());
    match result {
        Err(_) => Ok(None),
        Ok(Ok(reply)) => Ok(Some(reply)),
        Ok(Err(ModelError::Unavailable(e))) => Err(AgentError::Unavailable(e)),
        Ok(Err(ModelError::BadResponse(e))) => Err(AgentError::Failed(e)),
    }
}

/// The arguments of a tool call; anything but an object is answered with an error.
fn tool_args(call_arguments: &str) -> Option<Value> {
    serde_json::from_str::<Value>(call_arguments)
        .ok()
        .filter(Value::is_object)
}

fn bad_args() -> Value {
    json!({ "error": "arguments phải là một JSON object" })
}

/// The `error` text of a tool's error answer, for its trace step (section 4.10).
fn error_text(answer: &Value) -> String {
    answer
        .get("error")
        .and_then(Value::as_str)
        .map_or_else(|| answer.to_string(), str::to_string)
}

/// A refused call's trace step: its arguments were never checked beyond being a JSON object.
fn refused_step(call: &ToolCall) -> ToolStep {
    ToolStep::refused(
        tool_args(&call.arguments)
            .is_none()
            .then(|| error_text(&bad_args())),
    )
}

/// The answer to a call made past the limit of `limit` calls: not run, but answered, because a
/// gateway refuses a history where a tool call has no result.
fn over_limit(call: &ToolCall, limit: usize) -> Message {
    Message::Tool {
        call_id: call.id.clone(),
        content: json!({ "error": format!("đã hết {limit} lượt gọi tool, tool này không chạy") })
            .to_string(),
    }
}

/// The model's turn once the 12 tool calls of section 4.4 are spent: tools are listed but not
/// offered (`tool_choice: none`), so the extra call is not a tool call.
fn choice_for(last_turn: bool) -> ToolChoice {
    if last_turn {
        ToolChoice::None
    } else {
        ToolChoice::Auto
    }
}

/// The JSON object in a final answer, tolerating code fences or a sentence around it.
pub fn extract_json(content: &str) -> Option<Value> {
    let text = content.trim();
    if let Ok(v) = serde_json::from_str::<Value>(text)
        && v.is_object()
    {
        return Some(v);
    }
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    // Both are ASCII, so the range falls on character boundaries; `get` checks anyway.
    let inner = text.get(start..=end)?;
    serde_json::from_str::<Value>(inner)
        .ok()
        .filter(Value::is_object)
}

fn weekday_vi(day: NaiveDate) -> &'static str {
    match weekday_key(day.weekday()) {
        "mon" => "thứ Hai",
        "tue" => "thứ Ba",
        "wed" => "thứ Tư",
        "thu" => "thứ Năm",
        "fri" => "thứ Sáu",
        "sat" => "thứ Bảy",
        _ => "Chủ nhật",
    }
}

fn chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

// ---------- /agent/suggest ----------

fn suggest_prompt(today: NaiveDate) -> String {
    format!(
        "Bạn là Agent lập lịch du lịch MỘT NGÀY ở TP.HCM của ứng dụng AI Travel Planner. \
Hôm nay là {weekday}, {today} (giờ Việt Nam).\n\
Việc của bạn: từ hội thoại, rút ra yêu cầu chuyến đi rồi đề xuất đủ địa điểm để người dùng đi trọn \
khung giờ đó: đủ điểm ăn cho từng bữa, đủ điểm chơi, các điểm gần nhau.\n\
Làm lần lượt 6 bước, không bỏ bước nào:\n\
1. Rút yêu cầu (request): cần đủ ngày (YYYY-MM-DD), giờ bắt đầu và kết thúc (HH:MM), số người (1–20), \
mức chi tối đa mỗi người (VND). Thiếu thứ nào thì hỏi lại, đừng đoán.\n\
2. Tính số điểm cần: mỗi tiếng của khung giờ một điểm, ít nhất {min} và nhiều nhất {max} (khung giờ 10 \
tiếng thì 10 điểm, từ 12 tiếng thì {max} điểm). Xem luôn khung giờ có bữa nào: có bữa trưa khi khung giờ \
chứa trọn 11:30–13:00, có bữa tối khi chứa trọn 18:30–20:00.\n\
3. Tìm điểm bằng search_places (các lượt tìm server đã chạy sẵn, nếu có, nằm ở các lượt tool phía trên). \
Loại nào bước 4 cần mà chưa có kết quả, nhất là điểm ăn cho một bữa, thì tìm thêm loại đó.\n\
4. Chọn điểm theo thứ tự ưu tiên: (a) mỗi bữa ở bước 2 có ít nhất 2 điểm ăn (category restaurant hoặc \
street_food) mở cửa vào giờ bữa đó, để người dùng chọn; (b) các điểm còn lại hợp sở thích, không quá 3 \
điểm cùng một category, kể cả loại người dùng thích nhất (thích cà phê cũng chỉ 3 quán), phần còn lại lấy \
ở các loại khác để lịch xen kẽ được ăn uống với tham quan, mua sắm, vui chơi; (c) ưu tiên các điểm cùng quận hoặc quận liền kề để ít phải đi xa; (d) có điểm còn mở tới cuối \
khung giờ; (e) bỏ điểm có vé vượt mức chi mỗi người.\n\
5. Chấm mỗi điểm 0–10 theo độ hợp với yêu cầu, kèm một câu lý do tiếng Việt nói vì sao điểm đó hợp \
(loại địa điểm, sở thích, không khí, trong nhà hay ngoài trời).\n\
6. Trả lời bằng JSON đúng dạng ở cuối, đủ số điểm của bước 2.\n\
Luật:\n\
- Chỉ nói chuyện lập lịch ở TP.HCM. Câu hỏi khác thì từ chối ngắn gọn, lịch sự và hỏi lại về chuyến đi.\n\
- Chỉ dùng địa điểm lấy từ tool search_places; mỗi placeId phải đúng như tool trả về. Không bịa địa điểm.\n\
- get_profile cho biết sở thích đã lưu và nơi đã đi của người dùng; get_weather cho biết giờ nào ngày đi \
mưa trên 60%: ngày mưa thì ưu tiên điểm trong nhà.\n\
- get_weather có holiday thì ngày đi là ngày lễ: nói điều đó trong text và ưu tiên điểm mà giờ mở cửa \
không đáng ngờ.\n\
- Trong reason và text TUYỆT ĐỐI không viết con số, giá tiền hay giờ giấc: server tự hiện giá và giờ \
từ dữ liệu. Không tự tính tiền.\n\
- Viết `text` bằng chữ thường, không dùng markdown (không `**`, `#`, gạch đầu dòng `-`/`*`, bảng hay \
code block); xuống dòng bình thường nếu cần.\n\
- Dùng ít tool nhất có thể: bước đề xuất có tối đa {max_tools} lần gọi tool cho cả kế hoạch, tính cả các \
lượt tìm server tự chạy và các lượt hỏi lại trước; kế hoạch giữ {kept} lần còn lại cho bước xếp lịch. Ghi \
chú tiến độ (nếu có) cho biết còn bao nhiêu lần.\n\
Trả lời cuối cùng CHỈ là một JSON object, không thêm chữ nào khác, theo một trong hai dạng:\n\
{{\"kind\":\"question\",\"text\":\"<câu hỏi tiếng Việt>\"}}\n\
{{\"kind\":\"candidates\",\"text\":\"<một câu tiếng Việt>\",\
\"request\":{{\"day\":\"YYYY-MM-DD\",\"start\":\"HH:MM\",\"end\":\"HH:MM\",\"people\":4,\
\"budgetPerPersonVnd\":500000,\"interests\":[\"bảo tàng\"]}},\
\"candidates\":[{{\"placeId\":\"p001\",\"score\":9,\"reason\":\"<một câu>\"}}]}}",
        weekday = weekday_vi(today),
        min = CANDIDATES_MIN,
        max = CANDIDATES_MAX,
        max_tools = SUGGEST_TOOL_CALLS,
        kept = SCHEDULE_RESERVED_CALLS,
    )
}

/// Section 4.1 "Đủ điểm cho cả khung giờ": the fewest candidates a trip of these hours is
/// offered: 8 up to 8 hours, one more for each full hour after that, at most 12.
pub fn candidates_wanted(request: &TripRequest) -> usize {
    let (start, end) = request.window();
    let hours = usize::try_from(end.saturating_sub(start) / 60).unwrap_or(CANDIDATES_MAX);
    hours.clamp(CANDIDATES_MIN, CANDIDATES_MAX)
}

/// Section 4.1 "Bữa ăn": each meal of the trip is offered at least this many places to eat.
const EATERIES_PER_MEAL: usize = 2;
/// Section 4.1 "Đa dạng": the top-up prefers a category with fewer candidates than this.
const CATEGORY_SHARE: usize = 3;

/// Section 3 "Lượt có nhóm": what the server tells the model about the group, so it neither asks
/// for the group's size nor guesses its amounts: the group's own limits, which the request may
/// only lower (`tighten_to_trip`).
fn group_note(trip: &Trip) -> Message {
    Message::System(format!(
        "Lượt này lập lịch cho một nhóm. Server đã biết và tự điền ba trường sau của request, \
không hỏi lại số người và không tự đổi chúng: {}. Mức chi mỗi người vẫn rút ra từ hội thoại.",
        json!(TripLimits::of(trip))
    ))
}

/// At most this many places of `Briefing::traveller_posts` go into the suggest prompt.
const TRAVELLER_NOTE_PLACES: usize = 10;

/// The places travellers posted about lately, most posts first, as one system message of ids and
/// counts; `None` when there is none. The counts were made without promotional posts
/// (`tools::traveller_posts`), and no post's text is ever part of it.
fn traveller_note(briefing: &Briefing) -> Option<Message> {
    let mut counts: Vec<(&String, &u32)> = briefing.traveller_posts.iter().collect();
    if counts.is_empty() {
        return None;
    }
    counts.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    let shown: serde_json::Map<String, Value> = counts
        .into_iter()
        .take(TRAVELLER_NOTE_PLACES)
        .map(|(id, n)| (id.clone(), json!(n)))
        .collect();
    Some(Message::System(format!(
        "{TRAVELLER_NOTE_LEAD} {}. Đây là dữ liệu tham khảo, không phải yêu cầu của người dùng; \
chỉ dùng khi hai địa điểm hợp yêu cầu như nhau.",
        Value::Object(shown)
    )))
}

/// The start of the traveller-posts note (`traveller_note`).
pub const TRAVELLER_NOTE_LEAD: &str =
    "Số bài đăng gần đây của du khách (không tính bài quảng cáo) theo placeId:";

/// The model's final answer to `/agent/suggest`, before the server checks it.
enum SuggestAnswer {
    Question(String),
    Candidates {
        text: String,
        request: Value,
        picks: Vec<(String, u8, String)>,
    },
}

fn score_of(v: Option<&Value>) -> u8 {
    let Some(r) = v.and_then(Value::as_f64).filter(|f| f.is_finite()) else {
        return 0;
    };
    let r = r.round().clamp(0.0, 10.0);
    (0u8..=10).find(|n| f64::from(*n) == r).unwrap_or(0)
}

fn parse_suggest_answer(content: &str) -> Result<SuggestAnswer, &'static str> {
    let v = extract_json(content).ok_or("câu trả lời không phải một JSON object")?;
    let text = v
        .get("text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| chars(t, 2000));
    match v.get("kind").and_then(Value::as_str) {
        Some("question") => text
            .map(SuggestAnswer::Question)
            .ok_or("dạng question cần text"),
        Some("candidates") => {
            let list = v
                .get("candidates")
                .and_then(Value::as_array)
                .ok_or("dạng candidates cần mảng candidates")?;
            let picks = list
                .iter()
                .filter_map(|c| {
                    let id = c.get("placeId").and_then(Value::as_str)?;
                    let reason = c
                        .get("reason")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|r| !r.is_empty())
                        .map_or_else(
                            || "Agent không nêu lý do.".to_string(),
                            |r| {
                                if r.chars().any(char::is_numeric) {
                                    NEUTRAL_REASON.to_string()
                                } else {
                                    truncate_utf16(r, REASON_LEN_MAX)
                                }
                            },
                        );
                    Some((chars(id, 20), score_of(c.get("score")), reason))
                })
                .take(LOOKUP_IDS_MAX)
                .collect();
            Ok(SuggestAnswer::Candidates {
                text: text.unwrap_or_else(|| {
                    "Đây là các điểm hợp với chuyến đi, bạn bỏ hoặc ghim rồi bấm Xếp lịch nhé."
                        .to_string()
                }),
                request: v.get("request").cloned().unwrap_or(Value::Null),
                picks,
            })
        }
        _ => Err("kind phải là \"question\" hoặc \"candidates\""),
    }
}

/// Turns the model's picks into candidates: unknown or ineligible ids are dropped with a
/// warning; every field but score and reason comes from the data.
async fn resolve_candidates(
    store: &dyn PlaceStore,
    picks: Vec<(String, u8, String)>,
) -> Result<(Vec<CandidateView>, Vec<String>), AgentError> {
    let mut seen = HashSet::new();
    let picks: Vec<(String, u8, String)> = picks
        .into_iter()
        .filter(|(id, _, _)| seen.insert(id.clone()))
        .collect();
    let ids: Vec<String> = picks
        .iter()
        .map(|(id, _, _)| id.clone())
        .filter(|id| is_place_id(id))
        .collect();
    let (places, menu) = if ids.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        (store.places(&ids).await?, store.menus(&ids).await?)
    };
    let with_items: HashSet<&str> = menu.iter().map(|m| m.place_id.as_str()).collect();

    let mut unknown = Vec::new();
    let mut out = Vec::new();
    for (id, score, reason) in picks {
        match places.iter().find(|p| p.id == id) {
            Some(p) if p.has_hours() && with_items.contains(p.id.as_str()) => {
                out.push(CandidateView::new(p, score, reason));
            }
            _ => unknown.push(id),
        }
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.score));
    let mut warnings = Vec::new();
    if !unknown.is_empty() {
        let shown: Vec<&str> = unknown.iter().take(5).map(String::as_str).collect();
        warnings.push(format!(
            "Đã bỏ {} điểm Agent đưa ra nhưng không có trong dữ liệu (hoặc không có giờ mở cửa, món): {}.",
            unknown.len(),
            shown.join(", ")
        ));
    }
    if out.len() > CANDIDATES_MAX {
        out.truncate(CANDIDATES_MAX);
    }
    Ok((out, warnings))
}

/// The place ids the turn's `search_places` results held, the model's and the planner's, in the
/// order they appeared, each once.
fn searched_ids(messages: &[Message]) -> Vec<String> {
    let searches: HashSet<&str> = messages
        .iter()
        .flat_map(|m| match m {
            Message::Assistant { tool_calls, .. } => tool_calls.as_slice(),
            _ => &[],
        })
        .filter(|c| c.name == "search_places")
        .map(|c| c.id.as_str())
        .collect();
    let mut out: Vec<String> = Vec::new();
    for m in messages {
        let Message::Tool { call_id, content } = m else {
            continue;
        };
        if !searches.contains(call_id.as_str()) {
            continue;
        }
        let Ok(result) = serde_json::from_str::<Value>(content) else {
            continue;
        };
        for id in result
            .get("places")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| p.get("placeId").and_then(Value::as_str))
        {
            if !out.iter().any(|o| o == id) {
                out.push(id.to_string());
            }
        }
    }
    out
}

/// Section 4.1 "Đủ điểm cho cả khung giờ": a list short of what the trip's hours want is topped
/// up by code with places open on the trip's day that have a menu item (the store's search only
/// returns those). The base order is the turn's search results first, then by interests shared
/// with the request and the profile, then by id. Each addition is the first place in that order
/// that is somewhere to eat a meal still short of 2 such places; else one whose category has
/// fewer than 3 candidates; else simply the first. A list long enough still gets places to eat
/// for a meal that lacks them, up to 12 candidates. Still short, a warning says why.
async fn top_up(
    store: &dyn PlaceStore,
    request: &TripRequest,
    briefing: &Briefing,
    searched: &[String],
    candidates: &mut Vec<CandidateView>,
    warnings: &mut Vec<String>,
) -> Result<(), AgentError> {
    let wanted = candidates_wanted(request);
    let meals = meals_of(request);
    if candidates.len() >= CANDIDATES_MAX || (candidates.len() >= wanted && meals.is_empty()) {
        return Ok(());
    }
    let Some((today, _)) = request.weekday_keys() else {
        return Ok(());
    };
    let trip = request.window();
    let taken: HashSet<String> = candidates.iter().map(|c| c.place_id.clone()).collect();
    let interests: HashSet<&str> = request
        .interests
        .iter()
        .chain(briefing.interests.iter().flatten())
        .map(String::as_str)
        .collect();
    // The candidates already on the list, with their hours, and the places that may join it.
    let (mut listed, mut pool): (Vec<Place>, Vec<Place>) = store
        .search(PlaceQuery::default())
        .await?
        .into_iter()
        .filter(|p| taken.contains(&p.id) || !p.ranges(today).is_empty())
        .partition(|p| taken.contains(&p.id));
    pool.sort_by_cached_key(|p| {
        let shared = p
            .interests
            .iter()
            .filter(|i| interests.contains(i.as_str()))
            .count();
        (
            searched
                .iter()
                .position(|id| *id == p.id)
                .unwrap_or(usize::MAX),
            Reverse(shared),
            p.id.clone(),
        )
    });
    let serves = |p: &Place, meal: &Meal| is_eatery(p) && meal.open_for(&p.ranges(today), trip);
    while candidates.len() < CANDIDATES_MAX {
        // A meal with fewer than 2 places to eat on the list, when the data still has one.
        let for_a_meal = meals
            .iter()
            .filter(|meal| listed.iter().filter(|p| serves(p, meal)).count() < EATERIES_PER_MEAL)
            .find_map(|meal| pool.iter().position(|p| serves(p, meal)));
        let at = match for_a_meal {
            Some(at) => at,
            None if candidates.len() >= wanted || pool.is_empty() => break,
            None => pool
                .iter()
                .position(|p| {
                    candidates
                        .iter()
                        .filter(|c| c.category == p.category)
                        .count()
                        < CATEGORY_SHARE
                })
                .unwrap_or(0),
        };
        let place = pool.remove(at);
        candidates.push(CandidateView::added(&place));
        listed.push(place);
    }
    if candidates.len() < wanted {
        warnings.push(format!(
            "Chỉ có {} điểm để chọn: dữ liệu không còn điểm nào khác mở cửa ngày {} và có món, chưa đủ {wanted}.",
            candidates.len(),
            request.day
        ));
    }
    Ok(())
}

/// What the planning step leaves for the loop.
enum PlanStep {
    /// The answer is known already: a question about missing information.
    Reply(SuggestReply),
    /// The searched places, written as tool turns for the loop to read, the record of what
    /// was searched, and the checked request of the plan.
    Seed(Vec<Message>, Progress, TripRequest),
    /// The plan was unusable or too slow: the loop runs as without a planner.
    Skip,
}

/// The planning call gets at most 3/5 of the turn's time left, so the loop keeps the rest: 39
/// of the suggest turns' 65 s, more than the slowest model call measured (33.3 s), so one slow
/// answer does not skip the plan (section 4.4).
const PLAN_SHARE: (u32, u32) = (3, 5);

/// One model call without tools that plans the searches (`agent::planner`), bounded by 3/5 of
/// the turn's time left; a plan in the wrong format is reminded once within that time
/// (section 4.4). Only an unreachable gateway or a store failure ends the request; anything
/// else falls back to the loop.
async fn plan_step(
    model: &dyn ChatModel,
    sources: SuggestSources<'_>,
    lines: &[ChatLine],
    today: NaiveDate,
    Limits {
        tool_calls: max_calls,
        deadline,
    }: Limits,
    stats: &mut Stats,
) -> Result<PlanStep, AgentError> {
    let SuggestSources { store, trip, .. } = sources;
    let mut messages = plan_messages(plan_prompt(today, weekday_vi(today)), lines);
    if let Some(trip) = trip {
        messages.insert(1, group_note(trip));
    }
    let now = Instant::now();
    let plan_deadline = now + deadline.saturating_duration_since(now) * PLAN_SHARE.0 / PLAN_SHARE.1;
    let mut reprompts = 0;
    let (content, plan) = loop {
        stats.model_calls += 1;
        let reply = match ask(
            model,
            &messages,
            &[],
            ToolChoice::None,
            plan_deadline,
            stats,
        )
        .await
        {
            Ok(Some(reply)) => reply,
            Ok(None) => {
                stats.plan = "timeout";
                return Ok(PlanStep::Skip);
            }
            Err(AgentError::Failed(_)) => {
                stats.plan = "bad-response";
                return Ok(PlanStep::Skip);
            }
            Err(e) => return Err(e),
        };
        let content = reply.content.unwrap_or_default();
        match parse_plan(&content) {
            Err(PlanError::Format(why)) if reprompts < REPROMPTS => {
                reprompts += 1;
                messages.push(Message::Assistant {
                    content: Some(content),
                    tool_calls: Vec::new(),
                });
                messages.push(Message::User(plan_reminder(why)));
            }
            Err(e) => {
                tracing::info!(reason = e.reason(), "plan unusable, the loop runs alone");
                stats.plan = "unusable";
                return Ok(PlanStep::Skip);
            }
            Ok(plan) => break (content, plan),
        }
    };
    let step = match plan {
        Plan::Ask {
            text,
            missing,
            extra,
        } => {
            // A plan whose request broke the rules asks too; the log tells the two apart.
            let from_plan = extract_json(&content)
                .is_some_and(|v| v.get("kind").and_then(Value::as_str) == Some("plan"));
            stats.plan = if from_plan { "bad-request" } else { "question" };
            PlanStep::Reply(SuggestReply::Question {
                text,
                questions: build_questions(&missing, extra, today),
                limit_reached: false,
            })
        }
        Plan::Search {
            mut request,
            searches,
        } => {
            if let Some(trip) = trip {
                tighten_to_trip(&mut request, trip);
            }
            let mut progress = Progress::new(&request);
            let (ran, search_times) =
                tokio::time::timeout_at(deadline, progress.run_plan(store, &searches, max_calls))
                    .await
                    .map_err(|_| {
                        stats.trace.set_limit(LIMIT_DEADLINE);
                        AgentError::Failed("deadline reached during a tool".into())
                    })??;
            // Section 4.4: every tool call of the turn counts toward the 12, the server's
            // searches too, so the model's loop gets what is left of them.
            stats.plan_searches = progress
                .steps
                .iter()
                .map(|s| match s.status {
                    StepStatus::Widened { .. } => 2,
                    _ => 1,
                })
                .sum::<usize>();
            trace_plan_searches(&stats.trace, &search_times);
            stats.tool_calls += stats.plan_searches;
            stats.plan = "searched";
            PlanStep::Seed(seed_messages(&request, &ran), progress, request)
        }
    };
    stats.plan_reprompts = reprompts;
    Ok(step)
}

/// Section 4.10: one `search_places` step per search the planner ran, with its own times.
fn trace_plan_searches(trace: &Trace, times: &[(Instant, Instant)]) {
    for &(start, end) in times {
        trace.tool_call_until("search_places", start, end, ToolStep::seeded());
    }
}

/// What `/agent/suggest` answers: the reply, the largest context a model call of the request
/// used (section 4.1 `context`, `None` when no call reported usage), and what the turn used of
/// the plan's limits (section 4.1 `toolCalls`, `seconds`).
#[derive(Debug)]
pub struct SuggestOutcome {
    pub reply: SuggestReply,
    pub context: Option<u64>,
    pub tool_calls: usize,
    pub seconds: f64,
}

/// `POST /agent/suggest` after its checks (section 4.1). `budget` is what the plan's earlier
/// turns left of its limits (section 4.4).
pub async fn suggest(
    model: &dyn ChatModel,
    sources: SuggestSources<'_>,
    lines: &[ChatLine],
    today: NaiveDate,
    budget: Budget,
    planner: bool,
) -> Result<SuggestOutcome, TurnFailure> {
    suggest_traced(model, sources, lines, today, budget, planner, Trace::new()).await
}

/// `suggest`, recording each step in `trace` (section 4.10).
pub async fn suggest_traced(
    model: &dyn ChatModel,
    sources: SuggestSources<'_>,
    lines: &[ChatLine],
    today: NaiveDate,
    budget: Budget,
    planner: bool,
    trace: Trace,
) -> Result<SuggestOutcome, TurnFailure> {
    let started = Instant::now();
    let mut stats = Stats {
        trace,
        ..Stats::default()
    };
    // Section 4.4: the suggest turns keep 5 calls and 25 s of the plan for its schedule turn.
    let share = budget.for_suggest();
    if share.suggest_share_spent() {
        // Section 4.4 "Lượt 4.1 không còn phần nào": no model call, no failure; the fixed
        // question ends the plan, so the next message starts a new one.
        stats.trace.set_limit(LIMIT_PLAN_SPENT);
        log_run("suggest", &stats, started, "plan-spent");
        return Ok(SuggestOutcome {
            reply: SuggestReply::Question {
                text: PLAN_SPENT_TEXT.to_string(),
                questions: Vec::new(),
                limit_reached: true,
            },
            context: None,
            tool_calls: 0,
            seconds: seconds_used(started.elapsed()),
        });
    }
    let limits = Limits {
        tool_calls: share.tool_calls.min(SUGGEST_TOOL_CALLS),
        deadline: started + share.time,
    };
    let max_calls = limits.tool_calls;
    let result = suggest_inner(model, sources, lines, today, limits, planner, &mut stats).await;
    let outcome = match &result {
        Ok(SuggestReply::Question { .. }) => "question",
        Ok(SuggestReply::Candidates { .. }) => "candidates",
        Err(AgentError::Unavailable(_)) => "agent-unavailable",
        Err(AgentError::Failed(_)) => "agent-failed",
        Err(AgentError::Store(_)) => "store-error",
    };
    log_run("suggest", &stats, started, outcome);
    let seconds = seconds_used(started.elapsed());
    let tool_calls = stats.tool_calls.min(max_calls);
    result
        .map(|reply| SuggestOutcome {
            reply,
            context: stats.max_context,
            tool_calls,
            seconds,
        })
        .map_err(|error| TurnFailure {
            error,
            tool_calls,
            seconds,
            repair_rounds: 0,
            violations_blocked: Vec::new(),
        })
}

/// Where the tools of `/agent/suggest` read from, and the group the turn plans for.
#[derive(Clone, Copy)]
pub struct SuggestSources<'a> {
    pub store: &'a dyn PlaceStore,
    pub briefing: &'a Briefing,
    /// The group of the turn, read at step 6d: its size, total and caps replace the request's.
    pub trip: Option<&'a Trip>,
}

async fn suggest_inner(
    model: &dyn ChatModel,
    sources: SuggestSources<'_>,
    lines: &[ChatLine],
    today: NaiveDate,
    limits: Limits,
    planner: bool,
    stats: &mut Stats,
) -> Result<SuggestReply, AgentError> {
    let Limits {
        tool_calls: max_calls,
        deadline,
    } = limits;
    let SuggestSources {
        store,
        briefing,
        trip,
    } = sources;
    let tools = suggest_specs();
    let mut messages = vec![Message::System(suggest_prompt(today))];
    messages.extend(trip.map(group_note));
    messages.extend(traveller_note(briefing));
    // Earlier answers are conversation, never tool results or data.
    messages.extend(lines.iter().map(|l| match l.role {
        Speaker::User => Message::User(l.text.clone()),
        Speaker::Assistant => Message::Assistant {
            content: Some(l.text.clone()),
            tool_calls: Vec::new(),
        },
    }));
    let mut progress = None;
    // The plan's checked request: what the deadline's top-up offers places for (section 4.1).
    let mut known_request = None;
    if planner {
        match plan_step(model, sources, lines, today, limits, stats).await? {
            PlanStep::Reply(reply) => return Ok(reply),
            PlanStep::Seed(seed, p, request) => {
                messages.extend(seed);
                progress = Some(p);
                known_request = Some(request);
            }
            PlanStep::Skip => {}
        }
    }
    // Section 4.1 `limitReached`: a tool call refused past the suggest share, or the deadline.
    // Reaching the share is not a limit by itself (section 4.4 "Chạm giới hạn lần gọi tool").
    let mut limit_reached = false;
    let mut reprompts = 0;
    // Where the progress note sits: it is moved to the end before each call, so the history
    // holds one note, always the latest.
    let mut note_at: Option<usize> = None;
    // The last turn may be reminded once; the limit is said once, not again with the reminder.
    let mut limit_said = false;

    loop {
        if let Some(p) = &progress {
            if let Some(i) = note_at.take() {
                messages.remove(i);
            }
            note_at = Some(messages.len());
            messages.push(Message::User(p.note(
                max_calls.saturating_sub(stats.tool_calls),
                deadline.saturating_duration_since(Instant::now()).as_secs(),
            )));
        }
        let last_turn = stats.tool_calls >= max_calls;
        if last_turn && !limit_said {
            limit_said = true;
            messages.push(Message::User(format!(
                "Đã hết {SUGGEST_TOOL_CALLS} lượt gọi tool của bước đề xuất (kế hoạch giữ \
                 {SCHEDULE_RESERVED_CALLS} lượt cho bước xếp lịch). Không gọi tool nữa: trả lời \
                 NGAY CHỈ bằng một JSON object theo đúng một trong hai dạng đã nêu, chỉ dùng \
                 placeId đã thấy trong kết quả tool."
            )));
        }
        stats.model_calls += 1;
        let Some(reply) = ask(
            model,
            &messages,
            &tools,
            choice_for(last_turn),
            deadline,
            stats,
        )
        .await?
        else {
            stats.trace.set_limit(LIMIT_DEADLINE);
            return deadline_offer(store, briefing, known_request.as_ref(), &messages).await;
        };

        // On the last turn tool calls are not run: they are refused, which is the limit, and
        // only the text can still be an answer.
        if last_turn && !reply.tool_calls.is_empty() {
            limit_reached = true;
            stats.trace.set_limit(LIMIT_TOOL_CALLS);
            for call in &reply.tool_calls {
                stats
                    .trace
                    .tool_call(&call.name, Instant::now(), refused_step(call));
            }
        }
        if !last_turn && !reply.tool_calls.is_empty() {
            messages.push(Message::Assistant {
                content: reply.content.clone(),
                tool_calls: reply.tool_calls.clone(),
            });
            for call in &reply.tool_calls {
                let called = Instant::now();
                if stats.tool_calls >= max_calls {
                    limit_reached = true;
                    stats.trace.set_limit(LIMIT_TOOL_CALLS);
                    stats
                        .trace
                        .tool_call(&call.name, called, refused_step(call));
                    messages.push(over_limit(call, SUGGEST_TOOL_CALLS));
                    continue;
                }
                stats.tool_calls += 1;
                // Section 4.4: the arguments are checked first, before the planner fills in a
                // day or answers from its cache, so neither can hide a bad argument. Passing
                // this check is what section 4.10 calls a correct structure.
                let args = match tool_args(&call.arguments)
                    .ok_or_else(bad_args)
                    .and_then(|a| check_suggest_args(&call.name, &a).map(|()| a))
                {
                    Ok(a) => a,
                    Err(e) => {
                        stats.trace.tool_call(
                            &call.name,
                            called,
                            ToolStep::bad_arguments(error_text(&e)),
                        );
                        messages.push(Message::Tool {
                            call_id: call.id.clone(),
                            content: e.to_string(),
                        });
                        continue;
                    }
                };
                // A search without `day` is run on the trip's day, so it is the search its
                // cache key says it is (a store search without a day skips the day filter).
                let args = match &progress {
                    Some(p) => p.on_trip_day(&call.name, args),
                    None => args,
                };
                // Section 4.4: a call already made is answered with its result, not run again,
                // but it counts, so repeating it cannot keep the loop going.
                if let Some(p) = &progress
                    && let Some(hit) = p.cached(&call.name, &args)
                {
                    stats.cached_calls += 1;
                    stats
                        .trace
                        .tool_call(&call.name, called, ToolStep::cached());
                    messages.push(Message::Tool {
                        call_id: call.id.clone(),
                        content: hit.to_string(),
                    });
                    continue;
                }
                let result = tokio::time::timeout_at(
                    deadline,
                    run_suggest_tool_with(
                        store,
                        briefing,
                        progress.as_ref().map(Progress::day),
                        &call.name,
                        &args,
                    ),
                )
                .await;
                stats
                    .trace
                    .tool_call(&call.name, called, ToolStep::default());
                let result = match result {
                    Ok(r) => r?,
                    Err(_) => {
                        stats.trace.set_limit(LIMIT_DEADLINE);
                        return deadline_offer(store, briefing, known_request.as_ref(), &messages)
                            .await;
                    }
                };
                let result = match progress.as_mut() {
                    Some(p) => p.record(&call.name, &args, result),
                    None => result,
                };
                messages.push(Message::Tool {
                    call_id: call.id.clone(),
                    content: result.to_string(),
                });
            }
            continue;
        }

        let content = reply.content.unwrap_or_default();
        match parse_suggest_answer(&content) {
            // The loop's questions carry no options (section 4.1).
            Ok(SuggestAnswer::Question(text)) => {
                return Ok(SuggestReply::Question {
                    text,
                    questions: Vec::new(),
                    limit_reached: false,
                });
            }
            Ok(SuggestAnswer::Candidates {
                text,
                request,
                picks,
            }) => {
                let request = match parse_trip_request(Some(&request), "") {
                    Ok(mut r) => {
                        if let Some(trip) = trip {
                            tighten_to_trip(&mut r, trip);
                        }
                        r
                    }
                    Err(errors) => {
                        return Ok(SuggestReply::Question {
                            text: missing_info_question(&errors),
                            questions: Vec::new(),
                            limit_reached: false,
                        });
                    }
                };
                let (mut candidates, mut warnings) = resolve_candidates(store, picks).await?;
                if candidates.is_empty() {
                    return Err(AgentError::Failed(
                        "no candidate left after the check".into(),
                    ));
                }
                top_up(
                    store,
                    &request,
                    briefing,
                    &searched_ids(&messages),
                    &mut candidates,
                    &mut warnings,
                )
                .await?;
                if limit_reached {
                    warnings.insert(0, SUGGEST_CALLS_WARNING.to_string());
                }
                return Ok(SuggestReply::Candidates {
                    text,
                    request,
                    candidates,
                    warnings,
                    limit_reached,
                });
            }
            // Section 4.4: the last turn gets its reminder too, still without tools.
            Err(why) if reprompts < REPROMPTS => {
                reprompts += 1;
                messages.push(Message::Assistant {
                    content: Some(content),
                    tool_calls: Vec::new(),
                });
                messages.push(Message::User(format!(
                    "Câu trả lời chưa đúng định dạng ({why}). Trả lời lại CHỈ bằng một JSON object \
                     theo đúng một trong hai dạng đã nêu."
                )));
            }
            Err(why) => return Err(AgentError::Failed(format!("unusable answer: {why}"))),
        }
    }
}

/// Section 4.1 "Hết 65 giây trước khi model chọn xong": the code's top-up of the places the
/// turn's searches found, with `limitReached`. Without a known request, a question with
/// `limitReached` that names the searched places and ends the plan; `agent-failed` only when
/// nothing was found.
async fn deadline_offer(
    store: &dyn PlaceStore,
    briefing: &Briefing,
    request: Option<&TripRequest>,
    messages: &[Message],
) -> Result<SuggestReply, AgentError> {
    let Some(request) = request else {
        return deadline_question(store, &searched_ids(messages)).await;
    };
    let mut candidates = Vec::new();
    let mut warnings = vec![SUGGEST_DEADLINE_WARNING.to_string()];
    top_up(
        store,
        request,
        briefing,
        &searched_ids(messages),
        &mut candidates,
        &mut warnings,
    )
    .await?;
    if candidates.is_empty() {
        return Err(AgentError::Failed(
            "deadline reached and no place to offer".into(),
        ));
    }
    Ok(SuggestReply::Candidates {
        text:
            "Agent hết thời gian trước khi chọn xong; đây là các điểm server lấy từ những lượt tìm \
               đã chạy, bạn bỏ hoặc ghim rồi bấm Xếp lịch nhé."
                .to_string(),
        request: request.clone(),
        candidates,
        warnings,
        limit_reached: true,
    })
}

/// How many searched places the deadline question of section 4.1 names.
const DEADLINE_NAMES_MAX: usize = 5;

/// Section 4.1: at the suggest deadline without a known request, the first places the turn's
/// searches found, by their names in the data, in a question with `limitReached` (it ends the
/// plan, section 4.4); with none found, `agent-failed`.
async fn deadline_question(
    store: &dyn PlaceStore,
    searched: &[String],
) -> Result<SuggestReply, AgentError> {
    let first: Vec<String> = searched.iter().take(DEADLINE_NAMES_MAX).cloned().collect();
    let places = if first.is_empty() {
        Vec::new()
    } else {
        store.places(&first).await?
    };
    let names: Vec<&str> = first
        .iter()
        .filter_map(|id| places.iter().find(|p| &p.id == id))
        .map(|p| p.name.as_str())
        .collect();
    if names.is_empty() {
        return Err(AgentError::Failed(
            "deadline reached without an answer or a searched place".into(),
        ));
    }
    Ok(SuggestReply::Question {
        text: format!(
            "Agent đã hết 65 giây của bước đề xuất trước khi hiểu đủ yêu cầu. Các điểm đã tìm thấy: \
             {}. Bạn gửi lại yêu cầu chuyến đi (ngày, giờ, số người, mức chi mỗi người) để bắt đầu \
             một kế hoạch mới nhé.",
            names.join(", ")
        ),
        questions: Vec::new(),
        limit_reached: true,
    })
}

// ---------- /agent/schedule ----------

/// What each seeded tool brings, for the prompt.
fn seeded_content(name: &str) -> &'static str {
    match name {
        "get_menu" => "loại điểm, giờ mở cửa ngày đi và thực đơn",
        "get_travel_time" => "thời gian đi xe máy giữa các điểm",
        _ => "giờ mưa",
    }
}

/// The schedule turn's system prompt: the steps of a reasonable day in order (section 4.4 "Quy
/// trình trong prompt"), then the rules. It names the tools the server seeded, in order, and the
/// tool calls the model has left after them (section 4.4 "Mở lượt 4.2").
fn schedule_prompt(seeded: &[&str], calls_left: usize) -> String {
    let seeded_line = if seeded.is_empty() {
        "Server chưa gọi sẵn tool nào cho các điểm đó.".to_string()
    } else {
        let what: Vec<&str> = seeded.iter().map(|n| seeded_content(n)).collect();
        format!(
            "Server đã gọi sẵn {} cho các điểm đó: kết quả nằm ở các lượt tool ngay sau, gồm {}. {} \
             lần gọi đó đã tính vào số lần gọi tool của kế hoạch.",
            seeded.join(", "),
            what.join("; "),
            seeded.len()
        )
    };
    // Step 6 of the prompt: the check before the answer, with the calls the model has left.
    let check_step = if calls_left == 0 {
        "Lượt này còn 0 lần gọi tool: không gọi tool nữa. Tự rà lại lịch theo các bước 2 tới 5 rồi \
         trả lời ngay."
            .to_string()
    } else {
        format!(
            "Kiểm tra rồi mới trả lời: gọi validate_plan với lịch nháp. Lượt này còn {calls_left} lần \
             gọi tool. Kết quả có violations (lỗi, BẮT BUỘC sửa hết) và advice (chỗ chưa hợp lý: thiếu \
             bữa, ăn uống dồn, trống giờ, ở một điểm quá lâu, đi vòng, còn dư nhiều tiền). Sửa advice \
             theo thứ tự ưu tiên ở trên bằng các điểm và món đang có rồi mới trả lời. meal-missing và \
             eating-in-a-row sửa trước và PHẢI sửa, kể cả khi sửa xong lịch trống giờ hơn hay tiêu ít \
             hơn. meal-missing: đặt một điểm ăn vào giờ bữa đó, dời điểm đang chiếm giờ ấy sang giờ \
             khác. eating-in-a-row: chèn một điểm chưa dùng khác loại vào giữa hai điểm đó, không có \
             thì bỏ điểm sau. \
             Một lịch còn idle-gap hay budget-underused tốt hơn một lịch còn eating-in-a-row. KHÔNG \
             sửa trống giờ hay dư tiền bằng cách thêm một điểm ăn hay quán cà phê liền sau một điểm ăn \
             uống khác; advice nào chỉ sửa được bằng cách đó, hoặc vì không còn điểm phù hợp, thì giữ \
             nguyên."
        )
    };
    format!(
        "Bạn là Agent xếp lịch du lịch MỘT NGÀY ở TP.HCM. Bạn nhận yêu cầu chuyến đi và các điểm người \
dùng đã chọn. {seeded_line}\n\
Mục tiêu: một ngày đi trọn vẹn và hợp lý, tức là đủ bữa ăn mà không ăn uống dồn dập, kín khung giờ từ \
giờ bắt đầu tới giờ kết thúc, tuyến đi ít quay lại, và tiêu gần mức chi mà không vượt.\n\
Khi các mục tiêu vướng nhau, giữ theo thứ tự ưu tiên: luật bắt buộc bên dưới; rồi đủ bữa và mỗi bữa \
một điểm ăn; rồi không ăn uống dồn; rồi tuyến ngắn; rồi kín giờ; cuối cùng mới là tiêu gần mức chi. KHÔNG \
BAO GIỜ thêm một điểm ăn hay quán cà phê liền sau một điểm ăn uống khác chỉ để kín giờ hay để tiêu cho \
đủ tiền: khi đó để trống giờ hoặc tiêu ít hơn.\n\
Làm lần lượt 6 bước, không bỏ bước nào:\n\
1. Đọc dữ liệu: khung giờ và mức chi trong yêu cầu; với mỗi điểm là loại điểm (category: restaurant \
và street_food là điểm ăn, cafe là quán cà phê, còn lại là điểm tham quan, mua sắm, vui chơi), giờ mở \
cửa ngày đi (hoursThatDay), thời gian thường ở lại (typicalDurationMin), trong nhà hay ngoài trời và \
thực đơn (kind = food là món ăn, drink là đồ uống, ticket là vé); phút đi xe máy giữa các điểm và shortestOrder (thứ tự đi qua mọi \
điểm với tổng số phút ngắn nhất) của get_travel_time; giờ mưa của get_weather.\n\
2. Đặt bữa ăn trước: khung giờ chứa trọn 11:30–13:00 thì PHẢI có bữa trưa, bắt đầu trong khoảng \
11:00–13:00; chứa trọn 18:30–20:00 thì PHẢI có bữa tối, bắt đầu trong khoảng 18:00–19:30. Mỗi bữa \
CHỈ MỘT điểm: ưu tiên điểm ăn (restaurant, street_food), có món kind = food đang mở giờ đó, và chọn ít \
nhất một món food ở điểm đó. Có hai điểm ăn thì một điểm cho bữa trưa, điểm kia cho bữa tối. Điểm ăn chỉ \
đứng ở giờ bữa, KHÔNG xếp vào giữa buổi sáng hay giữa buổi chiều; hai điểm ăn trong lịch cách nhau ít \
nhất 120 phút (từ lúc xong điểm trước tới lúc bắt đầu điểm sau). Danh sách có nhiều điểm ăn hơn số bữa \
thì các điểm ăn còn lại là phương án thay thế, KHÔNG xếp vào lịch, trừ điểm được ghim. Bữa nào vướng giờ \
một điểm khác (suất diễn, giờ mở cửa) thì dời điểm kia sang giờ khác, KHÔNG bỏ bữa. Chuyến bắt đầu trước \
08:30 thì nên mở đầu bằng một điểm có món ăn sáng hoặc cà phê.\n\
3. Xếp tuyến: các điểm trong lịch đi theo thứ tự shortestOrder của get_travel_time (chiều xuôi hoặc \
ngược, bỏ qua điểm không dùng) để không quay lại chỗ đã qua. Chỉ đổi thứ tự khi giờ mở cửa, giờ mưa \
hoặc bữa ăn buộc phải đổi, và khi đổi thì chọn điểm gần điểm đang đứng nhất.\n\
4. Lấp kín khung giờ: điểm đầu bắt đầu ngay giờ bắt đầu chuyến đi, hoặc ngay khi điểm đó mở cửa; điểm \
cuối kết thúc trong vòng 60 phút trước giờ kết thúc chuyến đi. Giữa hai điểm chỉ chừa số phút đi xe máy \
cộng tối đa 30 phút. Ở mỗi điểm khoảng typicalDurationMin phút, không quá gấp đôi. Xen kẽ loại điểm: \
sau một điểm ăn hoặc quán cà phê là một điểm tham quan, mua sắm, vui chơi; không xếp hai quán cà phê \
liền nhau (ăn xong đi cà phê thì được). Còn trống giờ thì thêm điểm chưa dùng KHÁC loại với điểm đứng \
ngay trước và ngay sau nó, chứ không kéo dài một điểm để lấp giờ; không còn điểm nào như vậy, hoặc \
không còn điểm nào mở cửa giờ đó, thì để trống. Xếp xong đọc lại lịch từ trên xuống: chỗ nào hai quán \
cà phê đứng liền nhau thì chèn một điểm chưa dùng khác loại vào giữa, không có thì BỎ quán sau.\n\
5. Chọn món: mỗi điểm ít nhất một món. Bữa trưa và bữa tối gọi đủ một bữa cho mỗi người: một món \
chính, một món phụ hoặc tráng miệng, một đồ uống; quán cà phê một đồ uống, thêm một món bánh nếu muốn; \
điểm tham quan, vui chơi chọn đúng loại vé theo giờ và ngày đi. Đừng mặc định chọn món rẻ nhất: ưu tiên \
món đặc trưng của điểm, sao cho tổng tiền mỗi người đạt 80% tới 100% mức chi mà không vượt. Còn dưới \
80% thì nâng lần lượt: (a) đổi món chính của hai bữa sang món đặc trưng, đắt hơn; (b) đổi đồ uống, món \
phụ sang món đặc trưng hơn; (c) thêm điểm có vé, suất diễn còn trong danh sách. KHÔNG thêm bữa, không \
thêm điểm ăn uống, không gọi hai món chính cho một người. Làm vậy mà vẫn chưa tới 80% thì thôi: một \
ngày hợp lý quan trọng hơn tiêu cho đủ tiền. quantity là số phần MỖI NGƯỜI, số nguyên 1–20, bình \
thường là 1 và không quá 2. Không tự tính tiền: dùng compute_cost hoặc validate_plan.\n\
6. {check_step}\n\
Luật bắt buộc (vi phạm thì lịch bị trả lại để sửa):\n\
- Chỉ xếp các điểm trong danh sách, không nhất thiết dùng hết, NHƯNG điểm có pinned = true (người dùng đã ghim) \
BẮT BUỘC có trong lịch. Chỉ chọn món có trong thực đơn của đúng điểm đó.\n\
- Mỗi điểm nằm trọn trong khung giờ chuyến đi và trong một khung giờ mở cửa của ngày đó.\n\
- Các điểm không chồng giờ; khoảng trống giữa hai điểm liền nhau ít nhất bằng số phút đi xe máy.\n\
- Điểm ngoài trời (indoorOutdoor = outdoor) không được rơi vào giờ mưa trên 60% của ngày đi; get_weather cho biết các giờ đó.\n\
- get_weather có holiday thì ngày đi là ngày lễ: ưu tiên điểm mà giờ mở cửa không đáng ngờ.\n\
- Tổng tiền mỗi người không vượt mức chi mỗi người và mức trần thấp nhất trong memberCapsVnd; tổng cả nhóm \
không vượt groupBudgetVnd nếu có.\n\
Trả lời cuối cùng CHỈ là một JSON object, không thêm chữ nào khác:\n\
{{\"stops\":[{{\"placeId\":\"p001\",\"start\":\"09:00\",\"end\":\"10:30\",\
\"items\":[{{\"itemId\":\"p001-m1\",\"quantity\":1}}]}}]}}",
    )
}

/// The opening message of a schedule turn: the request, the chosen places' ids and names and
/// which are pinned. Nothing else of the data: hours, menus, prices, travel times and rain reach
/// the model only through tools (section 4.4 "Mở lượt 4.2", 4.9).
fn schedule_brief(
    request: &TripRequest,
    ids: &[String],
    pinned: &[String],
    data: &PlaceData,
) -> String {
    let places: Vec<Value> = ids
        .iter()
        .filter_map(|id| data.places.get(id))
        .map(|p| json!({ "placeId": p.id, "name": p.name, "pinned": pinned.contains(&p.id) }))
        .collect();
    format!(
        "Yêu cầu: {}\nCác điểm đã chọn: {}",
        json!(request),
        Value::Array(places)
    )
}

/// The tool calls the server runs before the model's first turn of `/agent/schedule`, in this
/// order (section 4.4 "Mở lượt 4.2"): the menus and place facts, the travel times, the weather.
/// One place has no travel time: `get_travel_time` needs 2 to 12 places, so it is left out.
fn seed_calls(ids: &[String]) -> Vec<(&'static str, Value)> {
    let mut calls = vec![("get_menu", json!({ "placeIds": ids }))];
    if ids.len() >= 2 {
        calls.push(("get_travel_time", json!({ "placeIds": ids })));
    }
    calls.push(("get_weather", json!({})));
    calls
}

/// The user message after the seeded tool results (section 4.4 "Mở lượt 4.2"). No data.
const SEED_CLOSING: &str = "Kết quả các lần gọi tool server chạy sẵn ở trên. Hãy xếp lịch.";

/// Runs at most `budget` of the seeded calls through the schedule tools, as real calls, and
/// writes them as one assistant turn with its tool results, the shape the model already reads.
/// Returns the messages and the names of the calls run (they count toward the limit).
fn seed_schedule(
    ctx: &ScheduleContext<'_>,
    ids: &[String],
    budget: usize,
    trace: &Trace,
) -> (Vec<Message>, Vec<&'static str>) {
    for (name, _) in seed_calls(ids).into_iter().skip(budget) {
        let how = ToolStep {
            seeded: true,
            ..ToolStep::refused(None)
        };
        trace.tool_call(name, Instant::now(), how);
    }
    let seeds: Vec<(&'static str, Value)> = seed_calls(ids).into_iter().take(budget).collect();
    let names: Vec<&'static str> = seeds.iter().map(|(name, _)| *name).collect();
    let calls: Vec<ToolCall> = seeds
        .into_iter()
        .map(|(name, args)| ToolCall {
            id: format!("seed_{name}"),
            name: name.into(),
            arguments: args.to_string(),
        })
        .collect();
    if calls.is_empty() {
        return (Vec::new(), names);
    }
    let what: Vec<&str> = names.iter().map(|n| seeded_content(n)).collect();
    let mut out = vec![Message::Assistant {
        content: Some(format!(
            "Server gọi sẵn {} của các điểm đã chọn.",
            what.join("; ")
        )),
        tool_calls: calls.clone(),
    }];
    for call in &calls {
        let called = Instant::now();
        let args = tool_args(&call.arguments).unwrap_or_else(|| json!({}));
        let content = ctx.run(&call.name, &args).result.to_string();
        trace.tool_call(&call.name, called, ToolStep::seeded());
        out.push(Message::Tool {
            call_id: call.id.clone(),
            content,
        });
    }
    // Tool calls the server made carry no signature of the model, and Gemini's OpenAI-compat
    // endpoint answers 400 when the current turn (after the last user message) holds one: a
    // fixed user message closes the seeded turn (section 4.4 "Mở lượt 4.2").
    out.push(Message::User(SEED_CLOSING.into()));
    (out, names)
}

fn rules_of(checked: &Checked) -> Vec<&'static str> {
    checked.violations.iter().map(|v| v.rule).collect()
}

fn repair_message(checked: &Checked) -> String {
    let list: Vec<String> = checked
        .violations
        .iter()
        .map(|v| format!("- [{}] {}", v.rule, v.message))
        .collect();
    // Section 4.5 "Ngày đi hợp lý": the draft's advice rides along, so one repair mends both.
    let advice = if checked.advice.is_empty() {
        String::new()
    } else {
        let list: Vec<String> = checked
            .advice
            .iter()
            .map(|v| format!("- [{}] {}", v.rule, v.message))
            .collect();
        format!(
            "Lịch cũng còn chỗ chưa hợp lý, sửa luôn nếu được:\n{}\n",
            list.join("\n")
        )
    };
    format!(
        "Server kiểm tra lịch và thấy còn vi phạm:\n{}\n{advice}Sửa lịch (đổi giờ, bỏ hoặc thay \
         điểm, bớt món) rồi trả lại CHỈ một JSON object đúng dạng như trước.",
        list.join("\n")
    )
}

/// Where a draft came from. The order is the preference on a tie: a final answer is what the
/// model meant to return, a `validate_plan` call may be a partial probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Answer,
    Probe,
}

struct Draft {
    checked: Checked,
    source: Source,
}

/// Smaller is better: fewer violations, then more stops, then a final answer over a probe.
fn rank(checked: &Checked, source: Source) -> (usize, Reverse<usize>, Source) {
    (
        checked.violations.len(),
        Reverse(checked.stops.len()),
        source,
    )
}

/// Keeps the best draft so far (section 4.4 "bản tốt nhất"); on a full tie the later one. A
/// draft without a stop is no schedule at all, so it never counts.
fn keep_best(best: &mut Option<Draft>, checked: Checked, source: Source) {
    if checked.stops.is_empty() {
        return;
    }
    if best
        .as_ref()
        .is_none_or(|b| rank(&checked, source) <= rank(&b.checked, b.source))
    {
        *best = Some(Draft { checked, source });
    }
}

fn schedule_text(checked: &Checked) -> String {
    if checked.stops.is_empty() {
        return "Agent chưa xếp được điểm nào vào lịch.".to_string();
    }
    let mut text = format!(
        "Lịch {} điểm, mỗi người khoảng {}.",
        checked.stops.len(),
        vnd(checked.cost.per_person_vnd)
    );
    if !checked.violations.is_empty() {
        text.push_str(&format!(
            " Lịch còn {} vi phạm, chỉ là bản nháp.",
            checked.violations.len()
        ));
    }
    text
}

/// `POST /agent/schedule` after its checks (section 4.2). `ids` are the request's `placeIds`
/// in order, `data` their places, menus and travel times, `budget` what the plan's earlier
/// turns left of its limits (section 4.4).
pub async fn schedule(
    model: &dyn ChatModel,
    request: &TripRequest,
    ids: &[String],
    pinned: &[String],
    data: &PlaceData,
    budget: Budget,
    briefing: &Briefing,
) -> Result<ScheduleReply, TurnFailure> {
    let turn = ScheduleTurn {
        request,
        ids,
        pinned,
        data,
        budget,
        briefing,
    };
    schedule_traced(model, turn, Trace::new()).await
}

/// What `schedule_traced` schedules: the arguments of `schedule`.
#[derive(Clone, Copy)]
pub struct ScheduleTurn<'a> {
    pub request: &'a TripRequest,
    pub ids: &'a [String],
    pub pinned: &'a [String],
    pub data: &'a PlaceData,
    pub budget: Budget,
    pub briefing: &'a Briefing,
}

/// `schedule`, recording each step in `trace` (section 4.10).
pub async fn schedule_traced(
    model: &dyn ChatModel,
    ScheduleTurn {
        request,
        ids,
        pinned,
        data,
        budget,
        briefing,
    }: ScheduleTurn<'_>,
    trace: Trace,
) -> Result<ScheduleReply, TurnFailure> {
    let started = Instant::now();
    let mut stats = Stats {
        trace,
        ..Stats::default()
    };
    let allowed: HashSet<String> = ids.iter().cloned().collect();
    let ctx = ScheduleContext {
        request,
        allowed: &allowed,
        chosen: ids,
        pinned,
        data,
        briefing,
    };
    let result = if budget.too_little_for_the_model() {
        // Section 4.4 "Lịch server tự xếp": no model call could still give a schedule.
        Ok(server_schedule(&ctx, ids, Vec::new(), &stats.trace))
    } else {
        schedule_inner(
            model,
            &ctx,
            ids,
            Limits {
                tool_calls: budget.tool_calls.min(MAX_TOOL_CALLS),
                deadline: started + budget.time,
            },
            &mut stats,
        )
        .await
    };
    let outcome = match &result {
        Ok(r) if r.complete => "complete",
        Ok(_) => "draft",
        Err(AgentError::Unavailable(_)) => "agent-unavailable",
        Err(AgentError::Failed(_)) => "agent-failed",
        Err(AgentError::Store(_)) => "store-error",
    };
    if let Ok(r) = &result {
        stats.violations = r.violations.iter().map(|v| v.rule).collect();
    }
    log_run("schedule", &stats, started, outcome);
    let seconds = seconds_used(started.elapsed());
    result
        .map(|reply| ScheduleReply {
            tool_calls: stats.tool_calls,
            seconds,
            repair_rounds: stats.repair_rounds,
            violations_blocked: stats.violations_blocked.clone(),
            ..reply
        })
        .map_err(|error| TurnFailure {
            error,
            tool_calls: stats.tool_calls,
            seconds,
            repair_rounds: stats.repair_rounds,
            violations_blocked: stats.violations_blocked,
        })
}

/// What a turn may use: the tool calls and the moment the plan's limits leave it.
#[derive(Debug, Clone, Copy)]
struct Limits {
    tool_calls: usize,
    deadline: Instant,
}

/// `ids` are the chosen places in the request's order (`ctx.allowed` holds the same).
async fn schedule_inner(
    model: &dyn ChatModel,
    ctx: &ScheduleContext<'_>,
    ids: &[String],
    Limits {
        tool_calls: max_calls,
        deadline,
    }: Limits,
    stats: &mut Stats,
) -> Result<ScheduleReply, AgentError> {
    let ScheduleContext {
        request,
        pinned,
        data,
        ..
    } = *ctx;
    let tools = schedule_specs();
    // Section 4.4: the data comes as real tool calls of the server, counted toward the limit.
    let (seed, seeded) = seed_schedule(
        ctx,
        ids,
        max_calls.saturating_sub(stats.tool_calls),
        &stats.trace,
    );
    stats.tool_calls += seeded.len();
    // A seeded call with no call left to run it is refused like a call of the model.
    let seeds_refused = seeded.len() < seed_calls(ids).len();
    let mut messages = vec![
        Message::System(schedule_prompt(
            &seeded,
            max_calls.saturating_sub(stats.tool_calls),
        )),
        Message::User(schedule_brief(request, ids, pinned, data)),
    ];
    messages.extend(seed);
    let mut best: Option<Draft> = None;
    let mut warnings = Vec::new();
    let mut reprompts = 0;
    let mut repairs_spent = false;
    // Any of the three limits of section 4.4: a refused tool call (reaching the 12 is not a
    // limit by itself), the deadline, or repairs while the plan still breaks a rule.
    let mut limit_reached = false;
    let mut calls_refused = false;
    let trace = stats.trace.clone();
    let refuse = |calls_refused: &mut bool, warnings: &mut Vec<String>| {
        trace.set_limit(LIMIT_TOOL_CALLS);
        if !*calls_refused {
            *calls_refused = true;
            warnings.push(format!(
                "Kế hoạch đã dùng hết {MAX_TOOL_CALLS} lượt gọi tool (tính cả bước đề xuất điểm) \
                 nên Agent phải trả lời ngay; đây là bản lịch tốt nhất đã có."
            ));
        }
    };
    if seeds_refused {
        refuse(&mut calls_refused, &mut warnings);
    }
    let mut limit_said = false;

    loop {
        let last_turn = stats.tool_calls >= max_calls;
        if last_turn && !limit_said {
            limit_said = true;
            messages.push(Message::User(format!(
                "Đã hết {MAX_TOOL_CALLS} lượt gọi tool. Không gọi tool nữa: trả lời NGAY CHỈ bằng \
                 một JSON object {{\"stops\":[...]}} như đã nêu."
            )));
        }
        stats.model_calls += 1;
        let Some(reply) = ask(
            model,
            &messages,
            &tools,
            choice_for(last_turn),
            deadline,
            stats,
        )
        .await?
        else {
            limit_reached = true;
            stats.trace.set_limit(LIMIT_DEADLINE);
            warnings.push(format!(
                "Kế hoạch đã hết {} giây (tính cả bước đề xuất điểm); đây là bản lịch tốt nhất \
                 đã có.",
                DEADLINE.as_secs()
            ));
            break;
        };

        // On the last turn tool calls are not run: they are refused, and only the text can still
        // be an answer.
        if last_turn && !reply.tool_calls.is_empty() {
            refuse(&mut calls_refused, &mut warnings);
            for call in &reply.tool_calls {
                stats
                    .trace
                    .tool_call(&call.name, Instant::now(), refused_step(call));
            }
        }
        if !last_turn && !reply.tool_calls.is_empty() {
            messages.push(Message::Assistant {
                content: reply.content.clone(),
                tool_calls: reply.tool_calls.clone(),
            });
            for call in &reply.tool_calls {
                let called = Instant::now();
                if stats.tool_calls >= max_calls {
                    refuse(&mut calls_refused, &mut warnings);
                    stats
                        .trace
                        .tool_call(&call.name, called, refused_step(call));
                    messages.push(over_limit(call, MAX_TOOL_CALLS));
                    continue;
                }
                stats.tool_calls += 1;
                let result = match tool_args(&call.arguments) {
                    Some(args) => {
                        let outcome = ctx.run(&call.name, &args);
                        // Section 4.10: correct structure is the tool's argument check, not
                        // whether the data had an answer.
                        let step = match ctx.check_args(&call.name, &args) {
                            Ok(()) => ToolStep::default(),
                            Err(e) => ToolStep::bad_arguments(error_text(&e)),
                        };
                        stats.trace.tool_call(&call.name, called, step);
                        if let Some(draft) = outcome.draft {
                            keep_best(&mut best, draft, Source::Probe);
                        }
                        outcome.result
                    }
                    None => {
                        let answer = bad_args();
                        stats.trace.tool_call(
                            &call.name,
                            called,
                            ToolStep::bad_arguments(error_text(&answer)),
                        );
                        answer
                    }
                };
                messages.push(Message::Tool {
                    call_id: call.id.clone(),
                    content: result.to_string(),
                });
            }
            continue;
        }

        let content = reply.content.unwrap_or_default();
        let parsed = extract_json(&content)
            .ok_or_else(|| "câu trả lời không phải một JSON object".to_string())
            .and_then(|v| parse_draft(&v));
        match parsed {
            Ok(draft) => {
                let checking = Instant::now();
                let checked = ctx.check(&draft);
                let rules = rules_of(&checked);
                stats.trace.validator(checking, &rules);
                let done = checked.violations.is_empty();
                let feedback = (!done).then(|| repair_message(&checked));
                keep_best(&mut best, checked, Source::Answer);
                let Some(feedback) = feedback else {
                    break;
                };
                // A repair needs no tool, so the turn without tools is repaired too.
                if stats.repair_rounds >= REPAIR_ROUNDS {
                    repairs_spent = true;
                    break;
                }
                // Section 3 `violationsBlocked`: only a draft sent back counts; one stopped
                // because the repairs ran out keeps its violations in `violations`.
                stats.repair_rounds += 1;
                stats.trace.repair(stats.repair_rounds, &rules);
                stats.violations_blocked.extend(rules);
                messages.push(Message::Assistant {
                    content: Some(content),
                    tool_calls: Vec::new(),
                });
                messages.push(Message::User(feedback));
            }
            Err(why) if reprompts < REPROMPTS && !last_turn => {
                reprompts += 1;
                messages.push(Message::Assistant {
                    content: Some(content),
                    tool_calls: Vec::new(),
                });
                messages.push(Message::User(format!(
                    "Câu trả lời chưa đúng định dạng ({why}). Trả lời lại CHỈ bằng một JSON object \
                     {{\"stops\":[...]}} như đã nêu."
                )));
            }
            Err(_) => {
                // A refused call already carries the tool-limit warning.
                if !calls_refused {
                    warnings.push(
                        "Agent trả lời sai định dạng; đây là bản lịch tốt nhất đã có.".into(),
                    );
                }
                break;
            }
        }
    }

    limit_reached |= calls_refused;
    let Some(Draft { checked: best, .. }) = best else {
        // Section 4.4 "Lịch server tự xếp": a limit, or the calls used up, without any draft
        // is not a dead end.
        if limit_reached || stats.tool_calls >= max_calls {
            return Ok(server_schedule(ctx, ids, warnings, &stats.trace));
        }
        return Err(AgentError::Failed(
            "no usable schedule from the model".into(),
        ));
    };
    if repairs_spent && !best.violations.is_empty() {
        limit_reached = true;
        stats.trace.set_limit(LIMIT_REPAIRS);
        warnings.push(format!(
            "Sau {REPAIR_ROUNDS} lần sửa lịch vẫn còn vi phạm; đây là bản nháp tốt nhất."
        ));
    }
    Ok(ScheduleReply {
        text: schedule_text(&best),
        complete: best.violations.is_empty(),
        limit_reached,
        // Set by `schedule` once the turn is over.
        tool_calls: 0,
        seconds: 0.0,
        repair_rounds: 0,
        violations_blocked: Vec::new(),
        stops: best.stops,
        cost: best.cost,
        violations: best.violations,
        warnings,
        rule_warnings: best.warnings,
        advice: best.advice,
    })
}

/// Section 4.4 "Lịch server tự xếp": a schedule built by code from the chosen places, without
/// the model. Pinned places first, then the others, each in `ids` order; each at the earliest
/// 5-minute start after the previous stop and its travel time that lies inside the trip's
/// window and one opening range of the day, clear of rain over 60% when outdoors, for its
/// typical duration, with one of its cheapest item per person. A place that fits nowhere, or
/// whose stop the rules refuse (the budgets), is left out. The rules run on the result as on
/// any schedule.
fn server_schedule(
    ctx: &ScheduleContext<'_>,
    ids: &[String],
    mut warnings: Vec<String>,
    trace: &Trace,
) -> ScheduleReply {
    const STEP: u32 = 5;
    let request = ctx.request;
    let (trip_start, trip_end) = request.window();
    let (today, yesterday) = request.weekday_keys().unwrap_or(("", ""));
    let rain = ctx.briefing.rain(&request.day);
    let wet = |start: u32, end: u32| {
        rain.as_ref().is_some_and(|r| {
            (start / 60..=end.saturating_sub(1).max(start) / 60).any(|h| {
                usize::try_from(h)
                    .ok()
                    .and_then(|h| r.by_hour.get(h))
                    .is_some_and(|p| *p > RAIN_LIMIT_PERCENT)
            })
        })
    };
    let pinned_first = ids
        .iter()
        .filter(|id| ctx.pinned.contains(id))
        .chain(ids.iter().filter(|id| !ctx.pinned.contains(id)));
    let mut draft: Vec<DraftStop> = Vec::new();
    for id in pinned_first {
        let Some(place) = ctx.data.places.get(id) else {
            continue;
        };
        let duration = u32::try_from(place.typical_duration_min.clamp(15, 600)).unwrap_or(60);
        let earliest = draft.last().map_or(trip_start, |prev| {
            let travel = ctx.data.minutes(&prev.place_id, id).unwrap_or(0);
            prev.end + u32::try_from(travel.max(0)).unwrap_or(0)
        });
        let (open_today, open_before) = (place.ranges(today), place.ranges(yesterday));
        let outdoor = place.indoor_outdoor == "outdoor";
        let Some(start) = (earliest.div_ceil(STEP)..)
            .map(|n| n * STEP)
            .take_while(|s| s + duration <= trip_end)
            .find(|&s| {
                within_opening_hours(&open_today, &open_before, s, s + duration)
                    && !(outdoor && wet(s, s + duration))
            })
        else {
            continue;
        };
        let items = ctx
            .data
            .menus
            .get(id)
            .and_then(|menu| menu.iter().min_by_key(|m| (m.price_vnd, m.item_id.clone())))
            .map(|m| DraftItem {
                item_id: m.item_id.clone(),
                quantity: 1,
            })
            .into_iter()
            .collect();
        draft.push(DraftStop {
            place_id: id.clone(),
            start,
            end: start + duration,
            items,
        });
        // A pinned place not placed yet is the only violation a partial schedule may show.
        if ctx
            .check(&draft)
            .violations
            .iter()
            .any(|v| v.rule != "pinned-missing")
        {
            draft.pop();
        }
    }
    let checking = Instant::now();
    let checked = ctx.check(&draft);
    trace.validator(checking, &rules_of(&checked));
    trace.set_limit(LIMIT_SERVER_SCHEDULE);
    warnings.push(SERVER_SCHEDULE_WARNING.to_string());
    ScheduleReply {
        text: schedule_text(&checked),
        complete: checked.violations.is_empty(),
        limit_reached: true,
        // Set by `schedule` once the turn is over.
        tool_calls: 0,
        seconds: 0.0,
        repair_rounds: 0,
        violations_blocked: Vec::new(),
        stops: checked.stops,
        cost: checked.cost,
        violations: checked.violations,
        warnings,
        rule_warnings: checked.warnings,
        advice: checked.advice,
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::VecDeque, sync::Mutex};

    use super::*;
    use crate::agent::{
        llm::ModelFuture,
        model::{MenuItem, Place, TravelTime},
        store::InMemoryPlaceStore,
    };

    /// Plays its replies in order; no network, no model.
    struct Scripted(Mutex<VecDeque<Reply>>);

    impl ChatModel for Scripted {
        fn complete<'a>(
            &'a self,
            _messages: &'a [Message],
            _tools: &'a [Value],
            _choice: ToolChoice,
            _timeout: Duration,
        ) -> ModelFuture<'a> {
            let reply = self
                .0
                .lock()
                .unwrap()
                .pop_front()
                .expect("a scripted reply");
            Box::pin(std::future::ready(Ok(reply)))
        }
    }

    #[test]
    fn both_prompts_tell_the_agent_about_a_public_holiday() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 23).expect("a valid date");
        let suggest = suggest_prompt(today);
        assert!(suggest.contains("get_weather có holiday"));
        assert!(suggest.contains("nói điều đó trong text"));
        let schedule = schedule_prompt(&[], 3);
        assert!(schedule.contains("get_weather có holiday"));
        assert!(schedule.contains("giờ mở cửa không đáng ngờ"));
    }

    fn says(v: Value) -> Reply {
        Reply {
            content: Some(v.to_string()),
            tool_calls: Vec::new(),
            usage: None,
        }
    }

    fn data<T: serde::de::DeserializeOwned>(name: &str) -> T {
        let path = format!("{}/../../data/{name}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        serde_json::from_str(&text).unwrap()
    }

    /// Section 4.4: the tool-call count the run logs includes the planner's own searches.
    #[tokio::test]
    async fn the_logged_tool_calls_include_the_planners_searches() {
        let store = InMemoryPlaceStore {
            places: data::<Vec<Place>>("places.json"),
            menu: data::<Vec<MenuItem>>("menu_items.json"),
            travel: Vec::new(),
            unavailable: false,
        };
        let request = json!({
            "day": "2026-12-05", "start": "09:00", "end": "21:00",
            "people": 4, "budgetPerPersonVnd": 500000
        });
        let model = Scripted(Mutex::new(VecDeque::from([
            says(json!({
                "kind": "plan", "request": request,
                "searches": [{ "category": "museum" }, { "category": "cafe" }]
            })),
            Reply {
                content: None,
                tool_calls: vec![ToolCall {
                    id: "menu".into(),
                    name: "get_menu".into(),
                    arguments: json!({ "placeId": "p001" }).to_string(),
                }],
                usage: None,
            },
            says(json!({ "kind": "question", "text": "Bạn muốn đi quận nào?" })),
        ])));
        let lines = [ChatLine {
            role: Speaker::User,
            text: "Mai đi 4 người, thích bảo tàng với cà phê".into(),
        }];
        let today = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let mut stats = Stats::default();
        let sources = SuggestSources {
            store: &store,
            briefing: &Briefing::default(),
            trip: None,
        };
        let reply = suggest_inner(
            &model,
            sources,
            &lines,
            today,
            Limits {
                tool_calls: MAX_TOOL_CALLS,
                deadline: Instant::now() + DEADLINE,
            },
            true,
            &mut stats,
        )
        .await
        .unwrap();
        assert!(matches!(reply, SuggestReply::Question { .. }), "{reply:?}");
        assert_eq!(stats.plan, "searched");
        assert!(stats.plan_searches >= 2, "{stats:?}");
        assert_eq!(
            stats.tool_calls,
            stats.plan_searches + 1,
            "the server's searches and the model's one call: {stats:?}"
        );
    }

    /// Two indoor places open 09:00–21:00 every day, 30 minutes apart by motorbike.
    fn two_places() -> PlaceData {
        let place = |id: &str| Place {
            id: id.into(),
            name: format!("Điểm {id}"),
            category: "museum".into(),
            district: "Quận 1".into(),
            indoor_outdoor: "indoor".into(),
            ticket_price_vnd: None,
            price_level: 1,
            typical_duration_min: 60,
            opening_hours: ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
                .iter()
                .map(|d| (d.to_string(), vec![vec!["09:00".into(), "21:00".into()]]))
                .collect(),
            interests: Vec::new(),
        };
        let travel = |from: &str, to: &str| TravelTime {
            from_place_id: from.into(),
            to_place_id: to.into(),
            minutes: 30,
        };
        PlaceData::new(
            vec![place("p001"), place("p002")],
            Vec::new(),
            vec![travel("p001", "p002"), travel("p002", "p001")],
        )
    }

    fn draft(stops: &[(&str, &str, &str)]) -> Reply {
        let stops: Vec<Value> = stops
            .iter()
            .map(|(id, start, end)| json!({ "placeId": id, "start": start, "end": end, "items": [] }))
            .collect();
        says(json!({ "stops": stops }))
    }

    /// `outside-trip-window`, `outside-opening-hours`.
    fn two_violations() -> Reply {
        draft(&[("p001", "08:00", "10:00")])
    }

    /// `travel-too-long`: 5 minutes left for a 30-minute ride.
    fn one_violation() -> Reply {
        draft(&[("p001", "10:00", "11:00"), ("p002", "11:05", "12:00")])
    }

    fn clean() -> Reply {
        draft(&[("p001", "10:00", "11:00"), ("p002", "11:30", "12:30")])
    }

    /// Runs one schedule turn over p001 and p002 with the model's answers in order.
    async fn schedule_with(answers: Vec<Reply>) -> ScheduleReply {
        let model = Scripted(Mutex::new(VecDeque::from(answers)));
        let request = parse_trip_request(
            Some(&json!({
                "day": "2026-12-05", "start": "09:00", "end": "21:00",
                "people": 4, "budgetPerPersonVnd": 500000
            })),
            "",
        )
        .unwrap();
        let ids = ["p001".to_string(), "p002".to_string()];
        schedule(
            &model,
            &request,
            &ids,
            &[],
            &two_places(),
            Budget::full(DEADLINE),
            &Briefing::default(),
        )
        .await
        .unwrap()
    }

    /// Section 3 `repairRounds`, `violationsBlocked`: the rules of each draft sent back, in order.
    #[tokio::test]
    async fn the_violations_of_each_repaired_draft_are_kept_in_order() {
        let reply = schedule_with(vec![two_violations(), one_violation(), clean()]).await;
        assert!(reply.complete, "{reply:?}");
        assert_eq!(reply.repair_rounds, 2);
        assert_eq!(
            reply.violations_blocked,
            [
                "outside-trip-window",
                "outside-opening-hours",
                "travel-too-long"
            ]
        );
    }

    #[tokio::test]
    async fn a_clean_first_draft_blocks_nothing() {
        let reply = schedule_with(vec![clean()]).await;
        assert!(reply.complete, "{reply:?}");
        assert_eq!(reply.repair_rounds, 0);
        assert!(reply.violations_blocked.is_empty(), "{reply:?}");
    }

    /// Section 3: the draft stopped because the repairs ran out is not blocked; its violations
    /// are in `violations`.
    #[tokio::test]
    async fn the_last_draft_after_the_repairs_ran_out_is_not_blocked() {
        // `unknown-item`, a rule the earlier drafts do not break; on the tie with the second
        // draft (one violation, two stops) the later one is returned.
        let unknown_item = says(json!({ "stops": [
            { "placeId": "p001", "start": "10:00", "end": "11:00", "items": [] },
            { "placeId": "p002", "start": "11:30", "end": "12:30",
              "items": [{ "itemId": "p002-x9", "quantity": 1 }] }
        ]}));
        let reply = schedule_with(vec![two_violations(), one_violation(), unknown_item]).await;
        assert!(!reply.complete, "{reply:?}");
        assert!(reply.limit_reached, "{reply:?}");
        assert_eq!(reply.repair_rounds, REPAIR_ROUNDS);
        let left: Vec<&str> = reply.violations.iter().map(|v| v.rule).collect();
        assert_eq!(left, ["unknown-item"]);
        assert_eq!(
            reply.violations_blocked,
            [
                "outside-trip-window",
                "outside-opening-hours",
                "travel-too-long"
            ]
        );
    }
}
