//! JSON shapes of docs/contract/admin.md (sections 4.0 and 5.0) and the rules of its request
//! bodies and queries (sections 1, 4.2, 5.2–5.10). The Zod mirror is `packages/shared/src/admin.ts`.

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::{
    agent::{
        conversations::{MessageKind, Role, StoredMessage},
        trace::{RunRecord, Step, Turn},
        trace_store::{TracedConversation, TracedConversationDetail},
    },
    companions::model::ReportStatus,
    posts::model::{Author, Post, ReviewStatus, field_error, is_place_id},
};

/// Section 1: `note` and `detail`.
pub const NOTE_MAX: usize = 500;
/// Section 4.2.
pub const BUSINESS_NAME_MAX: usize = 80;
pub const CONTACT_MAX: usize = 120;
/// Sections 5.4 and 5.8: at most this many applications or reports per list.
pub const LIST_MAX: u32 = 100;
/// Section 5.6: at most this many businesses.
pub const BUSINESSES_MAX: u32 = 200;

/// Section 4.0 Application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Application {
    pub id: Uuid,
    pub status: ReviewStatus,
    pub business_name: String,
    /// Read by the applicant and admins only; never logged (section 1).
    pub contact: String,
    pub detail: Option<String>,
    pub place_id: Option<String>,
    pub review_note: Option<String>,
    pub reviewed_at: Option<String>,
    pub created_at: String,
}

/// Section 5.0 AdminApplication: Application plus `applicant`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminApplication {
    #[serde(flatten)]
    pub application: Application,
    pub applicant: Author,
}

/// Section 5.0 AdminPost: Post (with `reviewNote` always shown) plus `reviewedAt` and
/// `reviewedBy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminPost {
    #[serde(flatten)]
    pub post: Post,
    pub reviewed_at: Option<String>,
    pub reviewed_by: Option<Uuid>,
}

/// Section 5.0 Business.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Business {
    pub id: Uuid,
    pub display_name: String,
    pub avatar_path: Option<String>,
    pub approved_at: Option<String>,
}

/// Section 5.0 AdminReport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminReport {
    pub id: Uuid,
    pub status: String,
    pub reason: String,
    pub detail: Option<String>,
    pub reporter: Author,
    pub reported: Author,
    pub reported_hidden: bool,
    pub other_report_count: i64,
    pub created_at: String,
    pub updated_at: String,
    pub resolution_note: Option<String>,
    pub resolved_at: Option<String>,
}

/// Section 5.1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub pending_posts: i64,
    pub pending_applications: i64,
    pub open_reports: i64,
}

/// Section 5.7 response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BusinessFlag {
    pub user_id: Uuid,
    pub is_verified_business: bool,
}

/// Section 5.10 response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionVisibility {
    pub user_id: Uuid,
    pub hidden: bool,
}

/// Section 1: UTC, microseconds, `Z`.
fn timestamp(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Micros, true)
}

/// Section 5.11 AgentConversationSummary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConversationSummaryView {
    pub id: Uuid,
    pub title: String,
    pub user_id: Uuid,
    pub owner_name: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub message_count: u64,
    pub run_count: u64,
    pub last_outcome: Option<String>,
}

impl AgentConversationSummaryView {
    pub fn new(c: &TracedConversation) -> Self {
        Self {
            id: c.id,
            title: c.title.clone(),
            user_id: c.user_id,
            owner_name: c.owner_name.clone(),
            created_at: timestamp(c.created_at),
            updated_at: timestamp(c.updated_at),
            message_count: c.message_count,
            run_count: c.run_count,
            last_outcome: c.last_outcome.clone(),
        }
    }
}

/// Section 5.12: a message, as `docs/contract/agent.md` 4.7 shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentMessageView {
    pub id: i64,
    pub role: Role,
    pub kind: MessageKind,
    pub text: String,
    pub payload: Option<Value>,
    pub context_tokens: Option<u32>,
    pub created_at: String,
}

impl AgentMessageView {
    pub fn new(m: &StoredMessage) -> Self {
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

/// Section 5.12: one step of an AgentRun (`docs/contract/agent.md` 4.10).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepView {
    pub seq: u32,
    pub kind: String,
    pub name: String,
    pub start_ms: u64,
    pub duration_ms: u64,
    pub ok: bool,
    pub detail: Value,
}

impl StepView {
    pub fn new(s: &Step) -> Self {
        Self {
            seq: s.seq,
            kind: s.kind.clone(),
            name: s.name.clone(),
            start_ms: s.start_ms,
            duration_ms: s.duration_ms,
            ok: s.ok,
            detail: match &s.detail {
                Value::Object(_) => s.detail.clone(),
                _ => Value::Object(Map::new()),
            },
        }
    }
}

/// Section 5.12 AgentRun.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRunView {
    pub run_id: Uuid,
    pub turn: Turn,
    pub message_id: Option<i64>,
    pub started_at: String,
    pub elapsed_ms: u64,
    pub outcome: String,
    pub model: Option<String>,
    pub tool_calls: u64,
    pub model_calls: u64,
    pub repair_rounds: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub steps: Vec<StepView>,
}

impl AgentRunView {
    pub fn new(r: &RunRecord) -> Self {
        let mut steps: Vec<StepView> = r.steps.iter().map(StepView::new).collect();
        steps.sort_by_key(|s| s.seq);
        Self {
            run_id: r.run_id,
            turn: r.turn,
            message_id: r.message_id,
            started_at: timestamp(r.started_at),
            elapsed_ms: r.elapsed_ms,
            outcome: r.outcome.clone(),
            model: r.model.clone(),
            tool_calls: r.tool_calls,
            model_calls: r.model_calls,
            repair_rounds: r.repair_rounds,
            prompt_tokens: r.prompt_tokens,
            completion_tokens: r.completion_tokens,
            steps,
        }
    }
}

/// The `200` of section 5.12.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConversationView {
    pub id: Uuid,
    pub title: String,
    pub user_id: Uuid,
    pub owner_name: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub messages: Vec<AgentMessageView>,
    pub runs: Vec<AgentRunView>,
}

impl AgentConversationView {
    pub fn new(c: &TracedConversationDetail) -> Self {
        Self {
            id: c.id,
            title: c.title.clone(),
            user_id: c.user_id,
            owner_name: c.owner_name.clone(),
            created_at: timestamp(c.created_at),
            updated_at: timestamp(c.updated_at),
            messages: c.messages.iter().map(AgentMessageView::new).collect(),
            runs: c.runs.iter().map(AgentRunView::new).collect(),
        }
    }
}

/// A body of `POST /me/business-application` that passed section 4.2 (strings trimmed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewApplication {
    pub business_name: String,
    pub contact: String,
    pub detail: Option<String>,
    pub place_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Approve,
    Reject,
}

impl Decision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Reject => "reject",
        }
    }

    /// The status a pending post or application moves to.
    pub fn status(self) -> ReviewStatus {
        match self {
            Self::Approve => ReviewStatus::Approved,
            Self::Reject => ReviewStatus::Rejected,
        }
    }
}

/// A body of 5.3 or 5.5 that passed its rules: a rejection always carries a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub decision: Decision,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportDecision {
    Resolve,
    Dismiss,
}

impl ReportDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Resolve => "resolve",
            Self::Dismiss => "dismiss",
        }
    }

    pub fn status(self) -> ReportStatus {
        match self {
            Self::Resolve => ReportStatus::Resolved,
            Self::Dismiss => ReportStatus::Dismissed,
        }
    }
}

/// A body of 5.9 that passed its rules: `hide_profile` only with `Resolve`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportReview {
    pub decision: ReportDecision,
    pub hide_profile: bool,
    pub note: Option<String>,
}

// ---------- request rules ----------

/// Section 1 allows newline and tab only.
fn has_forbidden_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
}

/// Section 1: a note. Missing, `null` or blank is no note; `Err(())` means the error is in
/// `errors`.
fn note(
    obj: &Map<String, Value>,
    key: &str,
    errors: &mut Vec<Value>,
) -> Result<Option<String>, ()> {
    let pointer = format!("/{key}");
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.chars().count() > NOTE_MAX {
                errors.push(field_error(
                    &pointer,
                    &format!("must be at most {NOTE_MAX} characters"),
                ));
                Err(())
            } else if has_forbidden_control(s) {
                errors.push(field_error(
                    &pointer,
                    "must not contain control characters other than newline and tab",
                ));
                Err(())
            } else {
                Ok((!s.is_empty()).then(|| s.to_string()))
            }
        }
        Some(_) => {
            errors.push(field_error(&pointer, "must be null or a string"));
            Err(())
        }
    }
}

/// Section 4.2: a required string, trimmed, 1–`max` characters. Postgres `text` refuses NUL,
/// which would otherwise turn client input into a 500.
fn required_text(
    obj: &Map<String, Value>,
    key: &str,
    max: usize,
    errors: &mut Vec<Value>,
) -> Option<String> {
    let pointer = format!("/{key}");
    match obj.get(key) {
        None | Some(Value::Null) => {
            errors.push(field_error(&pointer, "is required"));
            None
        }
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.is_empty() {
                errors.push(field_error(&pointer, "must not be empty"));
                None
            } else if s.chars().count() > max {
                errors.push(field_error(
                    &pointer,
                    &format!("must be at most {max} characters"),
                ));
                None
            } else if s.contains('\0') {
                errors.push(field_error(&pointer, "must not contain a NUL character"));
                None
            } else {
                Some(s.to_string())
            }
        }
        Some(_) => {
            errors.push(field_error(&pointer, "must be a string"));
            None
        }
    }
}

/// Section 4.2. Every broken field is reported, not just the first. Whether `placeId` names a
/// real place is checked by the store.
pub fn parse_application(obj: &Map<String, Value>) -> Result<NewApplication, Vec<Value>> {
    let mut errors = Vec::new();
    let business_name = required_text(obj, "businessName", BUSINESS_NAME_MAX, &mut errors);
    let contact = required_text(obj, "contact", CONTACT_MAX, &mut errors);
    let detail = note(obj, "detail", &mut errors);
    let place_id = match obj.get("placeId") {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(s)) if is_place_id(s) => Some(Some(s.clone())),
        Some(_) => {
            errors.push(field_error(
                "/placeId",
                "must be null or a place id such as \"p001\"",
            ));
            None
        }
    };
    match (business_name, contact, detail, place_id) {
        (Some(business_name), Some(contact), Ok(detail), Some(place_id)) if errors.is_empty() => {
            Ok(NewApplication {
                business_name,
                contact,
                detail,
                place_id,
            })
        }
        _ => Err(errors),
    }
}

/// Sections 5.3 and 5.5.
pub fn parse_review(obj: &Map<String, Value>) -> Result<Review, Vec<Value>> {
    let mut errors = Vec::new();
    let decision = match obj.get("decision").and_then(Value::as_str) {
        Some("approve") => Some(Decision::Approve),
        Some("reject") => Some(Decision::Reject),
        _ => {
            errors.push(field_error(
                "/decision",
                "must be \"approve\" or \"reject\"",
            ));
            None
        }
    };
    let note = note(obj, "note", &mut errors);
    if decision == Some(Decision::Reject) && matches!(note, Ok(None)) {
        errors.push(field_error("/note", "is required to reject"));
    }
    match (decision, note) {
        (Some(decision), Ok(note)) if errors.is_empty() => Ok(Review { decision, note }),
        _ => Err(errors),
    }
}

/// Section 5.9.
pub fn parse_report_review(obj: &Map<String, Value>) -> Result<ReportReview, Vec<Value>> {
    let mut errors = Vec::new();
    let decision = match obj.get("decision").and_then(Value::as_str) {
        Some("resolve") => Some(ReportDecision::Resolve),
        Some("dismiss") => Some(ReportDecision::Dismiss),
        _ => {
            errors.push(field_error(
                "/decision",
                "must be \"resolve\" or \"dismiss\"",
            ));
            None
        }
    };
    let hide_profile = match obj.get("hideProfile") {
        None => Some(false),
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => {
            errors.push(field_error("/hideProfile", "must be true or false"));
            None
        }
    };
    if decision == Some(ReportDecision::Dismiss) && hide_profile == Some(true) {
        errors.push(field_error(
            "/hideProfile",
            "can only be true with \"resolve\"",
        ));
    }
    let note = note(obj, "note", &mut errors);
    match (decision, hide_profile, note) {
        (Some(decision), Some(hide_profile), Ok(note)) if errors.is_empty() => Ok(ReportReview {
            decision,
            hide_profile,
            note,
        }),
        _ => Err(errors),
    }
}

/// Section 5.7: `isVerifiedBusiness`, a JSON boolean.
pub fn parse_business_flag(obj: &Map<String, Value>) -> Result<bool, Vec<Value>> {
    obj.get("isVerifiedBusiness")
        .and_then(Value::as_bool)
        .ok_or_else(|| vec![field_error("/isVerifiedBusiness", "must be true or false")])
}

/// Section 5.10: `hidden`, a JSON boolean.
pub fn parse_hidden_flag(obj: &Map<String, Value>) -> Result<bool, Vec<Value>> {
    obj.get("hidden")
        .and_then(Value::as_bool)
        .ok_or_else(|| vec![field_error("/hidden", "must be true or false")])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap_or_default()
    }

    fn pointers(errors: &[Value]) -> Vec<&str> {
        errors
            .iter()
            .filter_map(|e| e["pointer"].as_str())
            .collect()
    }

    #[test]
    fn a_rejection_needs_a_note() {
        let errors = parse_review(&obj(json!({ "decision": "reject", "note": "  " }))).unwrap_err();
        assert_eq!(pointers(&errors), ["/note"]);
        let ok = parse_review(&obj(json!({ "decision": "approve" }))).unwrap();
        assert_eq!(ok.note, None);
    }

    #[test]
    fn notes_refuse_control_characters_and_length() {
        let errors = parse_review(&obj(json!({ "decision": "x", "note": "a\u{7}" }))).unwrap_err();
        assert_eq!(pointers(&errors), ["/decision", "/note"]);
        let long = "ệ".repeat(NOTE_MAX + 1);
        assert!(parse_review(&obj(json!({ "decision": "reject", "note": long }))).is_err());
        let fine = parse_review(&obj(json!({ "decision": "reject", "note": " a\nb\t " }))).unwrap();
        assert_eq!(fine.note.as_deref(), Some("a\nb"));
    }

    #[test]
    fn hide_profile_goes_with_resolve_only() {
        let errors =
            parse_report_review(&obj(json!({ "decision": "dismiss", "hideProfile": true })))
                .unwrap_err();
        assert_eq!(pointers(&errors), ["/hideProfile"]);
        let errors =
            parse_report_review(&obj(json!({ "decision": "resolve", "hideProfile": "yes" })))
                .unwrap_err();
        assert_eq!(pointers(&errors), ["/hideProfile"]);
        let ok = parse_report_review(&obj(json!({ "decision": "dismiss", "hideProfile": false })))
            .unwrap();
        assert!(!ok.hide_profile);
    }

    #[test]
    fn application_reports_every_broken_field() {
        let errors = parse_application(&obj(json!({
            "businessName": " ", "contact": 5, "detail": [], "placeId": "x"
        })))
        .unwrap_err();
        assert_eq!(
            pointers(&errors),
            ["/businessName", "/contact", "/detail", "/placeId"]
        );
        let ok = parse_application(&obj(
            json!({ "businessName": " Quán ", "contact": " 0901 " }),
        ))
        .unwrap();
        assert_eq!(ok.business_name, "Quán");
        assert_eq!(ok.contact, "0901");
        assert_eq!(ok.detail, None);
    }
}
