//! Agent turns as Arize Phoenix traces (docs/contract/agent.md section 4.12), off unless
//! `HERMES_PHOENIX_ENDPOINT` is set. One finished turn is one trace: a root span for the turn and
//! one child per step of its `Trace` (section 4.10). The trace id is the turn's run id, so a run
//! found in `/admin/logs` is found in Phoenix too. The caller's id and the turn's log lines are
//! not sent.
//!
//! `agent_runs.steps` holds no prompt. What the model was sent and answered comes from
//! `Observed`, a `ChatModel` wrapper that keeps the turn's calls in memory until the export, and
//! only when `HERMES_PHOENIX_CAPTURE` is not `metadata`.
//!
//! The export runs in a task of its own after the turn's message is saved. A failure is a
//! warning: it never changes a turn. OTLP/HTTP needs protobuf (Phoenix answers 415 to JSON); the
//! few fields used are encoded at the end of this file.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use serde_json::{Value, json};
use uuid::Uuid;

use crate::agent::{
    llm::{ChatModel, Message, ModelError, ModelFuture, Reply, ToolChoice, messages_json},
    planner::{Plan, parse_plan},
    trace::{MODEL, REPAIR, Step, TOOL, TracedRun, VALIDATOR},
};

pub const DEFAULT_PROJECT: &str = "claw-tracing";
const EXPORT_TIMEOUT: Duration = Duration::from_secs(5);
/// The most characters one text of a span carries.
const TEXT_MAX: usize = 50_000;

/// `HERMES_PHOENIX_CAPTURE`: how much of the model's messages leaves the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capture {
    /// Names, times, token counts and rule codes only.
    Metadata,
    /// Messages too, with emails, phone numbers and key-like strings removed (`sanitize`).
    Sanitized,
    /// Messages as they are.
    Full,
}

impl Capture {
    /// Anything but `metadata` and `full` is `Sanitized`, the default.
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "metadata" => Self::Metadata,
            "full" => Self::Full,
            _ => Self::Sanitized,
        }
    }

    fn text(self, text: &str) -> String {
        let safe = match self {
            Self::Full => text.to_string(),
            _ => sanitize(text),
        };
        match safe.char_indices().nth(TEXT_MAX) {
            Some((cut, _)) => format!("{}… [cut]", &safe[..cut]),
            None => safe,
        }
    }
}

#[derive(Clone)]
pub struct PhoenixConfig {
    /// The OTLP/HTTP traces URL, `/v1/traces` included.
    pub endpoint: String,
    /// Sent as a bearer token. Never logged: `Debug` prints it redacted.
    pub api_key: Option<String>,
    pub project: String,
    pub capture: Capture,
}

impl std::fmt::Debug for PhoenixConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhoenixConfig")
            .field("endpoint", &self.endpoint)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("project", &self.project)
            .field("capture", &self.capture)
            .finish()
    }
}

/// Sends finished turns to Phoenix.
pub struct Phoenix {
    config: PhoenixConfig,
    /// `None` when the TLS client could not be built; nothing is then sent.
    client: Option<reqwest::Client>,
}

impl Phoenix {
    /// Builds the client once; sends nothing.
    pub fn new(config: PhoenixConfig) -> Self {
        // As in `WebhookNotifier::new`: a second install returns Err and is harmless.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .timeout(EXPORT_TIMEOUT)
            .build()
            .inspect_err(|e| tracing::error!(error = %e, "building the Phoenix client"))
            .ok();
        Self { config, client }
    }

    /// Where a turn that was asked `input` keeps its texts; `None` when none may be sent.
    pub fn texts(&self, input: impl FnOnce() -> String) -> Option<TurnTexts> {
        (self.config.capture != Capture::Metadata).then(|| TurnTexts::new(input()))
    }

    pub async fn export(&self, run: TracedRun, texts: Option<TurnTexts>) {
        let Some(client) = &self.client else {
            return;
        };
        let texts = texts.map(|t| t.take()).unwrap_or_default();
        let spans = turn_spans(&run, &texts, self.config.capture);
        let body = encode_request(&self.config.project, run.record.run_id, &spans);
        let mut request = client
            .post(&self.config.endpoint)
            .header(reqwest::header::CONTENT_TYPE, "application/x-protobuf")
            .body(body);
        if let Some(key) = &self.config.api_key {
            request = request.bearer_auth(key);
        }
        match request.send().await {
            Ok(res) if res.status().is_success() => {}
            Ok(res) => {
                tracing::warn!(status = res.status().as_u16(), "Phoenix refused a trace");
            }
            Err(e) => tracing::warn!(error = %e.without_url(), "Phoenix is unreachable"),
        }
    }
}

// ---------- the model's messages ----------

#[derive(Debug)]
struct Call {
    messages: Vec<Value>,
    /// Whether tools were declared; only the planning call of a suggest turn has none.
    has_tools: bool,
    /// `None` when the deadline dropped the call.
    answer: Option<Result<Reply, ModelError>>,
}

#[derive(Debug, Default)]
struct Texts {
    input: Option<String>,
    output: Option<String>,
    /// The nth is the turn's nth `model` step.
    calls: Vec<Call>,
}

/// What was said in one turn: the user's request, each model call and the reply the user got.
/// Cloning shares them.
#[derive(Debug, Clone)]
pub struct TurnTexts(Arc<Mutex<Texts>>);

impl TurnTexts {
    fn new(input: String) -> Self {
        Self(Arc::new(Mutex::new(Texts {
            input: Some(input),
            ..Texts::default()
        })))
    }

    /// The text of the message that ended the turn.
    pub fn set_output(&self, text: &str) {
        self.lock().output = Some(text.to_string());
    }

    fn lock(&self) -> MutexGuard<'_, Texts> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn take(&self) -> Texts {
        std::mem::take(&mut *self.lock())
    }
}

/// `inner`, each call kept in `texts` when there is one.
pub struct Observed<'a> {
    inner: &'a dyn ChatModel,
    texts: Option<TurnTexts>,
}

impl<'a> Observed<'a> {
    pub fn new(inner: &'a dyn ChatModel, texts: Option<TurnTexts>) -> Self {
        Self { inner, texts }
    }
}

impl ChatModel for Observed<'_> {
    fn complete<'a>(
        &'a self,
        messages: &'a [Message],
        tools: &'a [Value],
        choice: ToolChoice,
        timeout: Duration,
    ) -> ModelFuture<'a> {
        let answer = self.inner.complete(messages, tools, choice, timeout);
        let Some(texts) = &self.texts else {
            return answer;
        };
        // Kept before the call, so one the deadline drops still shows what was asked.
        let at = {
            let mut texts = texts.lock();
            texts.calls.push(Call {
                messages: messages_json(messages),
                has_tools: !tools.is_empty(),
                answer: None,
            });
            texts.calls.len() - 1
        };
        Box::pin(async move {
            let answer = answer.await;
            if let Some(call) = texts.lock().calls.get_mut(at) {
                call.answer = Some(answer.clone());
            }
            answer
        })
    }
}

// ---------- spans ----------

#[derive(Debug, Clone, PartialEq)]
enum Attr {
    Text(String),
    Int(u64),
}

#[derive(Debug, Clone, PartialEq)]
struct Span {
    name: String,
    /// Unix nanoseconds.
    start: u64,
    end: u64,
    attrs: Vec<(String, Attr)>,
    /// `Some` marks the span failed.
    error: Option<String>,
}

impl Span {
    fn set(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.attrs.push((key.into(), Attr::Text(value.into())));
    }

    fn count(&mut self, key: &str, value: u64) {
        self.attrs.push((key.into(), Attr::Int(value)));
    }
}

/// The turn's spans, the root first (OpenInference attribute names, which Phoenix reads).
fn turn_spans(run: &TracedRun, texts: &Texts, capture: Capture) -> Vec<Span> {
    let r = &run.record;
    let started = u64::try_from(r.started_at.timestamp_nanos_opt().unwrap_or(0)).unwrap_or(0);
    let at = |ms: u64| started.saturating_add(ms.saturating_mul(1_000_000));
    let failed = matches!(
        r.outcome.as_str(),
        "agent-unavailable" | "agent-failed" | "store-error" | "timeout"
    );
    let mut root = Span {
        name: format!("agent {}", r.turn.as_str()),
        start: started,
        end: at(r.elapsed_ms),
        attrs: Vec::new(),
        error: failed.then(|| r.outcome.clone()),
    };
    root.set("openinference.span.kind", "AGENT");
    root.set("session.id", r.conversation_id.to_string());
    root.set(
        "metadata",
        json!({
            "runId": r.run_id,
            "outcome": r.outcome,
            "limitHit": run.limit_hit,
            "planSeq": run.plan_seq,
            "toolCalls": r.tool_calls,
            "modelCalls": r.model_calls,
            "repairRounds": r.repair_rounds,
        })
        .to_string(),
    );
    for (key, text) in [
        ("input.value", &texts.input),
        ("output.value", &texts.output),
    ] {
        if let Some(text) = text {
            root.set(key, capture.text(text));
        }
    }

    let mut calls = texts.calls.iter();
    let mut spans = vec![root];
    for (step, tool) in r.steps.iter().zip(tool_texts(&r.steps, &texts.calls)) {
        let call = if step.kind == MODEL {
            calls.next()
        } else {
            None
        };
        let mut span = step_span(step, at(step.start_ms));
        if step.kind == MODEL {
            model_attrs(&mut span, step, r.model.as_deref(), call, capture);
        }
        if let Some(tool) = tool {
            tool_attrs(&mut span, &tool, capture);
        }
        spans.push(span);
    }
    spans
}

/// What one tool call was asked and answered.
#[derive(Debug, Clone, PartialEq)]
struct ToolText {
    name: String,
    arguments: String,
    result: Option<String>,
}

/// The result shown on a planned search that found too few places (`Progress::run_plan`): the
/// model only ever gets the wider search's.
const WIDENED: &str = "Too few places: searched again with wider filters, see the next span.";

/// The last assistant message with tool calls and the results after it.
fn last_tool_turn(messages: &[Value]) -> VecDeque<ToolText> {
    let Some(at) = messages.iter().rposition(|m| m["tool_calls"].is_array()) else {
        return VecDeque::new();
    };
    let mut results = messages[at + 1..].iter().filter(|m| m["role"] == "tool");
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    messages[at]["tool_calls"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| ToolText {
            name: text(&c["function"]["name"]),
            arguments: text(&c["function"]["arguments"]),
            result: results.next().map(|m| text(&m["content"])),
        })
        .collect()
}

/// The calls the model asked for in `calls[at]`, their results read from the next request.
fn asked_tools(calls: &[Call], at: usize) -> VecDeque<ToolText> {
    let Some(Ok(reply)) = calls.get(at).and_then(|c| c.answer.as_ref()) else {
        return VecDeque::new();
    };
    let mut answered = calls
        .get(at + 1)
        .map(|next| last_tool_turn(&next.messages))
        .unwrap_or_default();
    reply
        .tool_calls
        .iter()
        .map(|c| ToolText {
            name: c.name.clone(),
            arguments: c.arguments.clone(),
            result: answered
                .pop_front()
                .filter(|a| a.name == c.name && a.arguments == c.arguments)
                .and_then(|a| a.result),
        })
        .collect()
}

/// The calls the server ran before `calls[next]`, which carries them. A planned search that was
/// widened is two steps but one call there; the plan says which.
fn seeded_tools(calls: &[Call], next: usize) -> VecDeque<ToolText> {
    let ran = calls
        .get(next)
        .map(|c| last_tool_turn(&c.messages))
        .unwrap_or_default();
    let plan = next
        .checked_sub(1)
        .and_then(|i| {
            calls
                .get(i)?
                .answer
                .as_ref()?
                .as_ref()
                .ok()?
                .content
                .as_deref()
        })
        .and_then(|text| parse_plan(text).ok());
    let Some(Plan::Search { searches, .. }) = plan else {
        return ran;
    };
    let mut out = VecDeque::new();
    for (i, tool) in ran.into_iter().enumerate() {
        if let Some(planned) = searches.get(i)
            && serde_json::from_str::<Value>(&tool.arguments).is_ok_and(|a| a != *planned)
        {
            out.push_back(ToolText {
                name: tool.name.clone(),
                arguments: planned.to_string(),
                result: Some(WIDENED.into()),
            });
        }
        out.push_back(tool);
    }
    out
}

/// For each step, the texts of its tool call when the turn's model calls hold them.
fn tool_texts(steps: &[Step], calls: &[Call]) -> Vec<Option<ToolText>> {
    let mut next = 0;
    let mut asked = VecDeque::new();
    let mut seeded = None;
    let mut out = Vec::with_capacity(steps.len());
    for step in steps {
        let is = |key: &str| step.detail[key] == true;
        let tool = match step.kind.as_str() {
            MODEL => {
                asked = asked_tools(calls, next);
                seeded = None;
                next += 1;
                None
            }
            // A call of the server past the limit was not run, so no message holds it.
            TOOL if is("seeded") && is("refused") => None,
            TOOL if is("seeded") => seeded
                .get_or_insert_with(|| seeded_tools(calls, next))
                .pop_front(),
            TOOL => asked.pop_front(),
            _ => None,
        };
        out.push(tool.filter(|t| t.name == step.name));
    }
    out
}

/// The most characters of a tool's arguments its span name shows.
const NAME_MAX: usize = 60;

fn tool_attrs(span: &mut Span, tool: &ToolText, capture: Capture) {
    let arguments = capture.text(&tool.arguments);
    // `search_places: cafe, Quận 1` tells the searches of a turn apart in the list.
    if let Ok(Value::Object(args)) = serde_json::from_str(&arguments) {
        let mut words: Vec<&str> = Vec::new();
        for (key, value) in &args {
            if let Some(word) = value.as_str()
                && key != "day"
                && !words.contains(&word)
            {
                words.push(word);
            }
        }
        if !words.is_empty() {
            let words: String = words.join(", ").chars().take(NAME_MAX).collect();
            span.name = format!("{}: {words}", span.name);
        }
    }
    span.set("input.value", arguments);
    span.set("input.mime_type", "application/json");
    if let Some(result) = &tool.result {
        span.set("output.value", capture.text(result));
        if result != WIDENED {
            span.set("output.mime_type", "application/json");
        }
    }
}

/// What the model decided, for its span's name.
fn decision(call: &Call) -> Option<String> {
    let reply = call.answer.as_ref()?.as_ref().ok()?;
    if !reply.tool_calls.is_empty() {
        let names: Vec<&str> = reply.tool_calls.iter().map(|c| c.name.as_str()).collect();
        return Some(format!("model → {}", names.join(", ")));
    }
    Some(
        if call.has_tools {
            "model → answer"
        } else {
            "model → search plan"
        }
        .into(),
    )
}

fn step_span(step: &Step, start: u64) -> Span {
    let kind = match step.kind.as_str() {
        MODEL => "LLM",
        TOOL => "TOOL",
        VALIDATOR => "GUARDRAIL",
        _ => "CHAIN",
    };
    let detail = step.detail.to_string();
    let mut span = Span {
        name: step.name.clone(),
        start,
        end: start.saturating_add(step.duration_ms.saturating_mul(1_000_000)),
        attrs: Vec::new(),
        error: (!step.ok).then(|| detail.clone()),
    };
    span.set("openinference.span.kind", kind);
    match step.kind.as_str() {
        TOOL => span.set("tool.name", step.name.clone()),
        VALIDATOR | REPAIR => span.set("output.value", detail.clone()),
        _ => {}
    }
    span.set("metadata", detail);
    span
}

fn model_attrs(
    span: &mut Span,
    step: &Step,
    model: Option<&str>,
    call: Option<&Call>,
    capture: Capture,
) {
    if let Some(model) = model {
        span.set("llm.model_name", model);
    }
    let tokens = |key: &str| step.detail.get(key).and_then(Value::as_u64);
    if let Some(prompt) = tokens("promptTokens") {
        let completion = tokens("completionTokens").unwrap_or(0);
        span.count("llm.token_count.prompt", prompt);
        span.count("llm.token_count.completion", completion);
        span.count("llm.token_count.total", prompt.saturating_add(completion));
    }
    let Some(call) = call else {
        return;
    };
    if let Some(name) = decision(call) {
        span.name = name;
    }
    // Tool calls and their results are on the tool spans; repeating them here would bury the
    // prompt. The count says that the model did get them.
    let mut shown = 0;
    let mut on_tool_spans: u64 = 0;
    for message in &call.messages {
        let mut message = message.clone();
        if message["role"] == "tool" {
            on_tool_spans += 1;
            continue;
        }
        if let Some(obj) = message.as_object_mut()
            && obj.remove("tool_calls").is_some()
            && obj
                .get("content")
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
        {
            continue;
        }
        message_attrs(
            span,
            &format!("llm.input_messages.{shown}"),
            &message,
            capture,
        );
        shown += 1;
    }
    if on_tool_spans > 0 {
        span.count("tool_results_on_tool_spans", on_tool_spans);
    }
    match &call.answer {
        Some(Ok(reply)) => {
            let answer = messages_json(&[Message::Assistant {
                content: reply.content.clone(),
                tool_calls: reply.tool_calls.clone(),
            }]);
            for message in &answer {
                message_attrs(span, "llm.output_messages.0", message, capture);
            }
        }
        Some(Err(ModelError::Unavailable(e) | ModelError::BadResponse(e))) => {
            span.error = Some(capture.text(e));
        }
        None => {}
    }
}

/// One message of the gateway's `messages` array (`llm::messages_json`).
fn message_attrs(span: &mut Span, prefix: &str, message: &Value, capture: Capture) {
    if let Some(role) = message["role"].as_str() {
        span.set(format!("{prefix}.message.role"), role);
    }
    if let Some(content) = message["content"].as_str() {
        span.set(format!("{prefix}.message.content"), capture.text(content));
    }
    for (i, call) in message["tool_calls"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let prefix = format!("{prefix}.message.tool_calls.{i}.tool_call");
        if let Some(id) = call["id"].as_str() {
            span.set(format!("{prefix}.id"), id);
        }
        if let Some(name) = call["function"]["name"].as_str() {
            span.set(format!("{prefix}.function.name"), name);
        }
        if let Some(arguments) = call["function"]["arguments"].as_str() {
            span.set(
                format!("{prefix}.function.arguments"),
                capture.text(arguments),
            );
        }
    }
}

// ---------- sanitizing ----------

/// How well-known keys and tokens start: OpenAI-style, Google, JWT, GitHub, Supabase.
const KEY_PREFIXES: [&str; 8] = [
    "sk-",
    "AIza",
    "eyJ",
    "ghp_",
    "gho_",
    "github_pat_",
    "sb_secret_",
    "sbp_",
];
const KEY_LEN_MIN: usize = 20;

/// `text` with emails, Vietnamese phone numbers and key-like strings replaced. A name typed in a
/// message is not recognised: use `metadata` when no message may leave the server.
fn sanitize(text: &str) -> String {
    let word_char = |c: char| c.is_alphanumeric() || "@._%+-".contains(c);
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        if let Some(len) = phone_len(rest) {
            out.push_str("[PHONE]");
            rest = &rest[len..];
            continue;
        }
        let len = rest.find(|c| !word_char(c)).unwrap_or(rest.len());
        if len == 0 {
            out.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        }
        let (word, after) = rest.split_at(len);
        let email = word.split_once('@').is_some_and(|(user, host)| {
            !user.is_empty() && host.trim_end_matches('.').contains('.')
        });
        let key = word.len() >= KEY_LEN_MIN && KEY_PREFIXES.iter().any(|p| word.starts_with(p));
        out.push_str(match (email, key) {
            (true, _) => "[EMAIL]",
            (_, true) => "[SECRET]",
            _ => word,
        });
        rest = after;
    }
    out
}

/// The length of the phone number `text` starts with: `0` and 9 digits, or `84` and 9 digits
/// (`+` allowed), whole or in groups of at least 3 split by one space, dot or dash. Dates and
/// VND amounts do not have that shape.
fn phone_len(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let plus = usize::from(bytes.first() == Some(&b'+'));
    let mut digits = String::new();
    let mut group = 0;
    let mut i = plus;
    loop {
        match bytes.get(i) {
            Some(b) if b.is_ascii_digit() => {
                digits.push(char::from(*b));
                group += 1;
                i += 1;
            }
            Some(b' ' | b'.' | b'-')
                if group > 0 && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) =>
            {
                // `+84 912...`: the country code is the one short group.
                if group < 3 && digits != "84" {
                    return None;
                }
                group = 0;
                i += 1;
            }
            _ => break,
        }
        if digits.len() > 11 {
            return None;
        }
    }
    let phone = (digits.starts_with('0') && digits.len() == 10)
        || (digits.starts_with("84") && digits.len() == 11);
    (phone && group >= 3).then_some(i)
}

// ---------- OTLP protobuf (opentelemetry/proto/trace/v1/trace.proto) ----------

fn varint(out: &mut Vec<u8>, mut n: u64) {
    while n > 127 {
        out.push((n & 127) as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

/// A length-delimited field: bytes, a string or a message.
fn field(out: &mut Vec<u8>, number: u64, data: &[u8]) {
    varint(out, number << 3 | 2);
    varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

fn field_varint(out: &mut Vec<u8>, number: u64, n: u64) {
    varint(out, number << 3);
    varint(out, n);
}

fn field_fixed64(out: &mut Vec<u8>, number: u64, n: u64) {
    varint(out, number << 3 | 1);
    out.extend_from_slice(&n.to_le_bytes());
}

/// A `KeyValue`.
fn attribute(out: &mut Vec<u8>, number: u64, key: &str, value: &Attr) {
    let mut any = Vec::new();
    match value {
        Attr::Text(text) => field(&mut any, 1, text.as_bytes()),
        Attr::Int(n) => field_varint(&mut any, 3, *n),
    }
    let mut kv = Vec::new();
    field(&mut kv, 1, key.as_bytes());
    field(&mut kv, 2, &any);
    field(out, number, &kv);
}

/// 8 random bytes; the version digits of the UUID keep them from being all zero.
fn span_id() -> [u8; 8] {
    let mut id = [0; 8];
    id.copy_from_slice(&Uuid::new_v4().as_bytes()[..8]);
    id
}

/// An `ExportTraceServiceRequest` of one trace: `spans[0]` is the root, the others its children.
fn encode_request(project: &str, trace: Uuid, spans: &[Span]) -> Vec<u8> {
    let root_id = span_id();
    let mut scope_spans = Vec::new();
    let mut scope = Vec::new();
    field(&mut scope, 1, b"atp-api");
    field(&mut scope_spans, 1, &scope);
    for (i, span) in spans.iter().enumerate() {
        let mut s = Vec::new();
        field(&mut s, 1, trace.as_bytes());
        if i == 0 {
            field(&mut s, 2, &root_id);
        } else {
            field(&mut s, 2, &span_id());
            field(&mut s, 4, &root_id);
        }
        field(&mut s, 5, span.name.as_bytes());
        field_varint(&mut s, 6, 1); // SPAN_KIND_INTERNAL
        field_fixed64(&mut s, 7, span.start);
        field_fixed64(&mut s, 8, span.end);
        for (key, value) in &span.attrs {
            attribute(&mut s, 9, key, value);
        }
        let mut status = Vec::new();
        match &span.error {
            Some(error) => {
                field(&mut status, 2, error.as_bytes());
                field_varint(&mut status, 3, 2); // STATUS_CODE_ERROR
            }
            None => field_varint(&mut status, 3, 1), // STATUS_CODE_OK
        }
        field(&mut s, 15, &status);
        field(&mut scope_spans, 2, &s);
    }
    let mut resource = Vec::new();
    for (key, value) in [
        ("service.name", "atp-api"),
        ("openinference.project.name", project),
    ] {
        attribute(&mut resource, 1, key, &Attr::Text(value.into()));
    }
    let mut resource_spans = Vec::new();
    field(&mut resource_spans, 1, &resource);
    field(&mut resource_spans, 2, &scope_spans);
    let mut request = Vec::new();
    field(&mut request, 1, &resource_spans);
    request
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};

    use super::*;
    use crate::agent::{
        llm::ToolCall,
        trace::{RunRecord, Turn},
    };

    fn step(seq: u32, kind: &str, name: &str, ok: bool, detail: Value) -> Step {
        Step {
            seq,
            kind: kind.into(),
            name: name.into(),
            start_ms: u64::from(seq) * 10,
            duration_ms: 5,
            ok,
            detail,
        }
    }

    const USER: Uuid = Uuid::from_u128(0xabc);

    fn run(outcome: &str, steps: Vec<Step>) -> TracedRun {
        TracedRun::from(RunRecord {
            run_id: Uuid::from_u128(1),
            conversation_id: Uuid::from_u128(2),
            user_id: USER,
            turn: Turn::Suggest,
            message_id: None,
            started_at: DateTime::<Utc>::from_timestamp(1, 0).unwrap(),
            elapsed_ms: 100,
            outcome: outcome.into(),
            model: Some("m1".into()),
            tool_calls: 1,
            model_calls: 2,
            repair_rounds: 0,
            prompt_tokens: 7,
            completion_tokens: 3,
            steps,
        })
    }

    fn text<'a>(span: &'a Span, key: &str) -> Option<&'a str> {
        span.attrs.iter().find_map(|(k, v)| match v {
            Attr::Text(t) if k == key => Some(t.as_str()),
            _ => None,
        })
    }

    fn steps() -> Vec<Step> {
        vec![
            step(0, TOOL, "search_places", true, json!({ "seeded": true })),
            step(
                1,
                MODEL,
                "model call",
                true,
                json!({ "outcome": "text", "promptTokens": 7, "completionTokens": 3 }),
            ),
            step(2, MODEL, "model call", false, json!({ "outcome": "error" })),
        ]
    }

    fn texts() -> Texts {
        let ask = |t: &str| messages_json(&[Message::System("s".into()), Message::User(t.into())]);
        let calls = vec![
            Call {
                has_tools: true,
                messages: ask("Mai đi bảo tàng, mail linh@example.com"),
                answer: Some(Ok(Reply {
                    content: Some("Được".into()),
                    ..Reply::default()
                })),
            },
            Call {
                has_tools: true,
                messages: ask("x"),
                answer: Some(Err(ModelError::Unavailable("gateway answered 503".into()))),
            },
        ];
        Texts {
            input: Some("Mai đi bảo tàng, mail linh@example.com".into()),
            output: Some("Agent chưa trả lời được.".into()),
            calls,
        }
    }

    #[test]
    fn each_step_is_a_span_and_the_nth_model_step_has_the_nth_call() {
        let spans = turn_spans(
            &run("agent-unavailable", steps()),
            &texts(),
            Capture::Sanitized,
        );
        assert_eq!(spans.len(), 4);
        assert_eq!(spans[0].name, "agent suggest");
        assert_eq!(
            (spans[0].start, spans[0].end),
            (1_000_000_000, 1_100_000_000)
        );
        assert_eq!(spans[0].error.as_deref(), Some("agent-unavailable"));
        assert_eq!(
            text(&spans[0], "input.value"),
            Some("Mai đi bảo tàng, mail [EMAIL]")
        );
        assert_eq!(
            text(&spans[0], "output.value"),
            Some("Agent chưa trả lời được.")
        );
        assert_eq!(text(&spans[1], "openinference.span.kind"), Some("TOOL"));
        assert_eq!(spans[2].start, 1_010_000_000);
        assert_eq!(
            text(&spans[2], "llm.output_messages.0.message.content"),
            Some("Được")
        );
        assert!(
            spans[2]
                .attrs
                .contains(&("llm.token_count.total".into(), Attr::Int(10)))
        );
        assert_eq!(spans[3].error.as_deref(), Some("gateway answered 503"));
    }

    fn asks(id: &str, name: &str, args: Value) -> ToolCall {
        ToolCall {
            id: id.into(),
            name: name.into(),
            arguments: args.to_string(),
        }
    }

    fn turn(calls: &[ToolCall], results: &[&str]) -> Vec<Message> {
        let mut out = vec![Message::Assistant {
            content: None,
            tool_calls: calls.to_vec(),
        }];
        out.extend(calls.iter().zip(results).map(|(c, r)| Message::Tool {
            call_id: c.id.clone(),
            content: (*r).into(),
        }));
        out
    }

    fn call(messages: &[Message], has_tools: bool, reply: Reply) -> Call {
        Call {
            messages: messages_json(messages),
            has_tools,
            answer: Some(Ok(reply)),
        }
    }

    #[test]
    fn each_tool_span_has_its_own_arguments_and_result() {
        let day = "2026-12-05";
        let plan = json!({
            "kind": "plan",
            "request": {
                "day": day, "start": "09:00", "end": "21:00", "people": 4,
                "budgetPerPersonVnd": 500_000, "interests": ["bảo tàng"]
            },
            "searches": [{ "category": "museum", "district": "Quận 1" }, { "category": "cafe" }],
        })
        .to_string();
        let Ok(Plan::Search { searches, .. }) = parse_plan(&plan) else {
            panic!("not a plan");
        };
        // The first search was widened: what ran last is not what was planned.
        let wide = json!({ "category": "museum" });
        let ran = [
            asks("plan_0", "search_places", wide),
            asks("plan_1", "search_places", searches[1].clone()),
        ];
        let mut history = vec![Message::System("s".into())];
        history.extend(turn(&ran, &["r-wide", "r-cafe"]));
        // Both of the model's calls carry the same id, as some gateways send them.
        let own = [
            asks("c", "get_weather", json!({})),
            asks("c", "get_menu", json!({ "placeIds": ["p1"] })),
        ];
        let first = call(
            &history,
            true,
            Reply {
                tool_calls: own.to_vec(),
                ..Reply::default()
            },
        );
        history.extend(turn(&own, &["r-weather", "r-menu"]));
        let text = |t: &str| Reply {
            content: Some(t.into()),
            ..Reply::default()
        };
        let texts = Texts {
            calls: vec![
                call(&[Message::User("u".into())], false, text(&plan)),
                first,
                call(&history, true, text("xong")),
            ],
            ..Texts::default()
        };
        let seeded = || json!({ "seeded": true });
        let model = |seq| step(seq, MODEL, "model call", true, json!({ "outcome": "text" }));
        let steps = vec![
            model(0),
            step(1, TOOL, "search_places", true, seeded()),
            step(2, TOOL, "search_places", true, seeded()),
            step(3, TOOL, "search_places", true, seeded()),
            model(4),
            step(5, TOOL, "get_weather", true, json!({})),
            step(6, TOOL, "get_menu", true, json!({})),
            model(7),
        ];
        let spans = turn_spans(
            &run("candidates", steps.clone()),
            &texts,
            Capture::Sanitized,
        );
        let names: Vec<&str> = spans.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names[1], "model → search plan");
        assert_eq!(names[2], "search_places: museum, Quận 1");
        assert_eq!(names[3], "search_places: museum");
        assert_eq!(names[4], "search_places: cafe");
        assert_eq!(names[5], "model → get_weather, get_menu");
        assert_eq!(names[8], "model → answer");
        let out = |i: usize| super::tests::text(&spans[i], "output.value");
        assert_eq!(out(2), Some(WIDENED));
        assert_eq!((out(3), out(4)), (Some("r-wide"), Some("r-cafe")));
        assert_eq!((out(6), out(7)), (Some("r-weather"), Some("r-menu")));
        // The results are on the tool spans only.
        for model in [&spans[5], &spans[8]] {
            assert!(!format!("{model:?}").contains("r-cafe"));
        }
        // No text at all when none may leave.
        let bare = turn_spans(
            &run("candidates", steps),
            &Texts::default(),
            Capture::Metadata,
        );
        assert_eq!(bare[2].name, "search_places");
        assert!(super::tests::text(&bare[2], "input.value").is_none());
    }

    #[test]
    fn metadata_keeps_no_message_and_no_mode_sends_the_user_id() {
        let phoenix = Phoenix::new(PhoenixConfig {
            endpoint: "http://127.0.0.1:9/v1/traces".into(),
            api_key: Some("k-secret".into()),
            project: DEFAULT_PROJECT.into(),
            capture: Capture::Metadata,
        });
        assert!(phoenix.texts(|| "x".into()).is_none());
        assert!(!format!("{:?}", phoenix.config).contains("k-secret"));
        let spans = turn_spans(
            &run("question", steps()),
            &Texts::default(),
            Capture::Metadata,
        );
        assert!(text(&spans[0], "input.value").is_none());
        assert!(!format!("{spans:?}").contains("_messages"));
        let full = turn_spans(&run("question", steps()), &texts(), Capture::Full);
        assert!(!format!("{full:?}").contains(&USER.to_string()));
    }

    #[test]
    fn sanitize_removes_contacts_and_keys_and_keeps_trip_data() {
        for (raw, clean) in [
            ("gọi 0912345678 nhé", "gọi [PHONE] nhé"),
            ("gọi +84 912 345 678.", "gọi [PHONE]."),
            ("0912.345.678", "[PHONE]"),
            ("mail a.b+c@x.vn.", "mail [EMAIL]"),
            (
                "{\"k\":\"AIzaSyA1234567890abcdefgh\"}",
                "{\"k\":\"[SECRET]\"}",
            ),
        ] {
            assert_eq!(sanitize(raw), clean);
        }
        for kept in [
            "05-12-2026 10:00, 4 người, 500000 VND, 1.000.000đ, p001",
            "{\"day\":\"2026-12-05\",\"start\":\"09:00\",\"budgetPerPersonVnd\":100000000}",
            "5b1f8f0e-2c6a-4d7e-9a43-0f6c2d1e8b77",
        ] {
            assert_eq!(sanitize(kept), kept);
        }
    }

    #[test]
    fn protobuf_fields_match_the_wire_format() {
        let mut out = Vec::new();
        field_varint(&mut out, 1, 150);
        assert_eq!(out, [0x08, 0x96, 0x01], "the example of the protobuf docs");
        out.clear();
        attribute(&mut out, 9, "k", &Attr::Text("v".into()));
        assert_eq!(out, [0x4a, 8, 0x0a, 1, b'k', 0x12, 3, 0x0a, 1, b'v']);
    }
}
