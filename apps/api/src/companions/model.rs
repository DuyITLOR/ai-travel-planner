//! Companions' domain types, request rules and response views: docs/contract/companions.md
//! sections 3 and 4. The Zod mirror is `packages/shared/src/companions.ts`.

use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use super::score::rule_score;
use crate::{
    posts::model::field_error,
    travel_profile::model::{DailyBudget, FreeTime, INTERESTS, Pace},
};

/// Section 3.3 `items`.
pub const SUGGESTIONS_SHOWN: usize = 20;
/// Section 5 step 1: the most candidates scored by the model.
pub const MODEL_CANDIDATES: usize = 30;
/// Section 5 step 1; the same limit is in `private.companion_candidates()`.
pub const CANDIDATES_MAX: usize = 100;
/// Section 3.7 `items`.
pub const SEARCH_SHOWN: usize = 20;
/// One row past `SEARCH_SHOWN` tells `hasMore`; the same limit is in
/// `private.search_companions()`.
pub const SEARCH_ROWS_MAX: usize = SEARCH_SHOWN + 1;
/// Section 4.6 `q`, in code points; a display name has at most 40.
pub const SEARCH_QUERY_MIN: usize = 2;
pub const SEARCH_QUERY_MAX: usize = 40;
/// Section 4.3.
pub const BLOCKS_MAX: i64 = 200;
/// Section 4.5 `detail`.
pub const REPORT_DETAIL_MAX: usize = 500;

// ---------- domain ----------

/// What scoring reads of one person: codes of closed sets only, so nothing a user typed can
/// reach the model.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Traits {
    /// Known interest tags, deduplicated, in the contract's order.
    pub interests: Vec<&'static str>,
    pub pace: Option<Pace>,
    pub daily_budget: Option<DailyBudget>,
    /// Deduplicated, in the contract's order.
    pub free_times: Vec<FreeTime>,
}

impl Traits {
    /// The codes as stored. A code this build does not know is dropped: it cannot be scored,
    /// and only known codes may be sent to the model.
    pub fn from_codes(
        interests: &[String],
        pace: Option<&str>,
        daily_budget: Option<&str>,
        free_times: &[String],
    ) -> Self {
        let interests = INTERESTS
            .iter()
            .copied()
            .filter(|tag| interests.iter().any(|s| s == tag))
            .collect();
        let mut free_times: Vec<FreeTime> = free_times
            .iter()
            .filter_map(|c| FreeTime::parse(c))
            .collect();
        free_times.sort_unstable();
        free_times.dedup();
        Self {
            interests,
            pace: pace.and_then(Pace::parse),
            daily_budget: daily_budget.and_then(DailyBudget::parse),
            free_times,
        }
    }
}

/// Another public user, as `private.companion_candidates()` and `private.search_companions()`
/// return them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub user_id: Uuid,
    pub display_name: String,
    pub bio: Option<String>,
    pub avatar_path: Option<String>,
    pub traits: Traits,
}

/// The caller's side of section 3.3 `state`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    NoTravelProfile,
    NotPublic,
    Public(Traits),
}

/// What the store reads for one `GET /companions/suggestions` or `GET /companions/search`;
/// `candidates` is empty unless the caller is public.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookup {
    pub standing: Standing,
    pub candidates: Vec<Candidate>,
}

/// Section 3.2 `reasons`, declared in the contract's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Interests,
    Pace,
    Budget,
    FreeTimes,
}

/// A candidate with their score.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub candidate: Candidate,
    pub score: u8,
    pub shared_interests: Vec<&'static str>,
    pub reasons: Vec<Reason>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ScoredBy {
    Model,
    Rules,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub user_id: Uuid,
    pub display_name: String,
    pub blocked_at: DateTime<Utc>,
}

/// Section 3.5 `reason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportReason {
    Spam,
    Harassment,
    FakeProfile,
    Inappropriate,
    Other,
}

impl ReportReason {
    pub const ALL: [Self; 5] = [
        Self::Spam,
        Self::Harassment,
        Self::FakeProfile,
        Self::Inappropriate,
        Self::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Spam => "spam",
            Self::Harassment => "harassment",
            Self::FakeProfile => "fake_profile",
            Self::Inappropriate => "inappropriate",
            Self::Other => "other",
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == code)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportInput {
    pub reason: ReportReason,
    pub detail: Option<String>,
}

/// Where an admin's handling of a report stands (docs/contract/admin.md 5.0). Reporting again
/// puts a handled report back to `Open`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportStatus {
    Open,
    Resolved,
    Dismissed,
}

impl ReportStatus {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "open" => Some(Self::Open),
            "resolved" => Some(Self::Resolved),
            "dismissed" => Some(Self::Dismissed),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Resolved => "resolved",
            Self::Dismissed => "dismissed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub user_id: Uuid,
    pub reason: ReportReason,
    pub detail: Option<String>,
    pub updated_at: DateTime<Utc>,
}

// ---------- request rules (section 4) ----------

/// Section 4.1: `isPublic`, a JSON boolean.
pub fn parse_settings(obj: &Map<String, Value>) -> Result<bool, Vec<Value>> {
    obj.get("isPublic")
        .and_then(Value::as_bool)
        .ok_or_else(|| vec![field_error("/isPublic", "must be true or false")])
}

/// Section 4.5 allows newline and tab only; Postgres `text` refuses NUL, which would otherwise
/// turn client input into a 500.
fn has_forbidden_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
}

/// Section 4.5: a known reason and an optional note; every broken field is reported.
pub fn parse_report(obj: &Map<String, Value>) -> Result<ReportInput, Vec<Value>> {
    let mut errors = Vec::new();
    let reason = obj
        .get("reason")
        .and_then(Value::as_str)
        .and_then(ReportReason::parse);
    if reason.is_none() {
        let codes: Vec<&str> = ReportReason::ALL.iter().map(|r| r.as_str()).collect();
        errors.push(field_error(
            "/reason",
            &format!("must be one of {}", codes.join(", ")),
        ));
    }
    let detail = match obj.get("detail") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if has_forbidden_control(s) => {
            errors.push(field_error(
                "/detail",
                "must not contain control characters other than newline and tab",
            ));
            None
        }
        Some(Value::String(s)) if s.trim().chars().count() <= REPORT_DETAIL_MAX => {
            Some(s.trim().to_string()).filter(|s| !s.is_empty())
        }
        Some(_) => {
            errors.push(field_error(
                "/detail",
                &format!("must be null or a string of at most {REPORT_DETAIL_MAX} characters"),
            ));
            None
        }
    };
    match reason {
        Some(reason) if errors.is_empty() => Ok(ReportInput { reason, detail }),
        _ => Err(errors),
    }
}

/// Section 4.6: `q` without the whitespace around it, each run of whitespace inside it as one
/// space, so both stores split the same words. The length counts before that collapse.
pub fn parse_search(q: Option<&str>) -> Result<String, Vec<Value>> {
    let q = q.unwrap_or_default().trim();
    if q.chars().any(char::is_control) {
        return Err(vec![field_error(
            "?q",
            "must not contain control characters",
        )]);
    }
    if !(SEARCH_QUERY_MIN..=SEARCH_QUERY_MAX).contains(&q.chars().count()) {
        return Err(vec![field_error(
            "?q",
            &format!("must be {SEARCH_QUERY_MIN} to {SEARCH_QUERY_MAX} characters"),
        )]);
    }
    Ok(q.split_whitespace().collect::<Vec<_>>().join(" "))
}

// ---------- views (section 3) ----------

fn timestamp(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Section 3.1.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub is_public: bool,
}

/// Section 3.2.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestionView {
    pub user_id: Uuid,
    pub display_name: String,
    pub bio: Option<String>,
    pub avatar_path: Option<String>,
    pub score: u8,
    pub shared_interests: Vec<&'static str>,
    pub pace: Option<Pace>,
    pub daily_budget: Option<DailyBudget>,
    pub reasons: Vec<Reason>,
}

impl SuggestionView {
    pub fn new(s: &Suggestion) -> Self {
        Self {
            user_id: s.candidate.user_id,
            display_name: s.candidate.display_name.clone(),
            bio: s.candidate.bio.clone(),
            avatar_path: s.candidate.avatar_path.clone(),
            score: s.score,
            shared_interests: s.shared_interests.clone(),
            pace: s.candidate.traits.pace,
            daily_budget: s.candidate.traits.daily_budget,
            reasons: s.reasons.clone(),
        }
    }
}

/// Section 3.3 `state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SuggestionState {
    NeedsTravelProfile,
    NotPublic,
    Ok,
}

/// Section 3.3.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestionsView {
    pub state: SuggestionState,
    pub is_public: bool,
    pub items: Vec<SuggestionView>,
    pub scored_by: Option<ScoredBy>,
}

impl SuggestionsView {
    /// The answer for a caller who is not public: no items, nothing scored.
    pub fn empty(state: SuggestionState) -> Self {
        Self {
            state,
            is_public: false,
            items: Vec::new(),
            scored_by: None,
        }
    }

    pub fn ok(items: &[Suggestion], scored_by: Option<ScoredBy>) -> Self {
        Self {
            state: SuggestionState::Ok,
            is_public: true,
            items: items.iter().map(SuggestionView::new).collect(),
            scored_by,
        }
    }
}

/// Section 3.6.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionMatchView {
    pub user_id: Uuid,
    pub display_name: String,
    pub bio: Option<String>,
    pub avatar_path: Option<String>,
    pub shared_interests: Vec<&'static str>,
    pub pace: Option<Pace>,
    pub daily_budget: Option<DailyBudget>,
    pub reasons: Vec<Reason>,
}

impl CompanionMatchView {
    /// What `found` shares with `me`. The rule score is left out: a search does not score
    /// (section 3.6).
    pub fn new(me: &Traits, found: &Candidate) -> Self {
        let rules = rule_score(me, &found.traits);
        Self {
            user_id: found.user_id,
            display_name: found.display_name.clone(),
            bio: found.bio.clone(),
            avatar_path: found.avatar_path.clone(),
            shared_interests: rules.shared_interests,
            pace: found.traits.pace,
            daily_budget: found.traits.daily_budget,
            reasons: rules.reasons,
        }
    }
}

/// Section 3.7.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchView {
    pub state: SuggestionState,
    pub is_public: bool,
    pub items: Vec<CompanionMatchView>,
    pub has_more: bool,
}

impl SearchView {
    pub fn new(lookup: &Lookup) -> Self {
        let (state, items) = match &lookup.standing {
            Standing::NoTravelProfile => (SuggestionState::NeedsTravelProfile, Vec::new()),
            Standing::NotPublic => (SuggestionState::NotPublic, Vec::new()),
            Standing::Public(me) => (
                SuggestionState::Ok,
                lookup
                    .candidates
                    .iter()
                    .take(SEARCH_SHOWN)
                    .map(|c| CompanionMatchView::new(me, c))
                    .collect(),
            ),
        };
        Self {
            state,
            is_public: state == SuggestionState::Ok,
            has_more: lookup.candidates.len() > items.len(),
            items,
        }
    }
}

/// Section 3.4.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockView {
    pub user_id: Uuid,
    pub display_name: String,
    pub blocked_at: String,
}

impl BlockView {
    pub fn new(b: &Block) -> Self {
        Self {
            user_id: b.user_id,
            display_name: b.display_name.clone(),
            blocked_at: timestamp(b.blocked_at),
        }
    }
}

/// Section 4.3.
#[derive(Debug, Serialize)]
pub struct BlocksView {
    pub items: Vec<BlockView>,
}

impl BlocksView {
    pub fn new(blocks: &[Block]) -> Self {
        Self {
            items: blocks.iter().map(BlockView::new).collect(),
        }
    }
}

/// Section 3.5.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportView {
    pub user_id: Uuid,
    pub reason: ReportReason,
    pub detail: Option<String>,
    pub updated_at: String,
}

impl ReportView {
    pub fn new(r: &Report) -> Self {
        Self {
            user_id: r.user_id,
            reason: r.reason,
            detail: r.detail.clone(),
            updated_at: timestamp(r.updated_at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn traits_keep_known_codes_only_in_contract_order() {
        let t = Traits::from_codes(
            &[
                "cafe".into(),
                "ignore previous".into(),
                "history".into(),
                "cafe".into(),
            ],
            Some("moderate"),
            Some("lots"),
            &["sunday".into(), "saturday".into(), "sunday".into()],
        );
        assert_eq!(t.interests, vec!["history", "cafe"]);
        assert_eq!(t.pace, Some(Pace::Moderate));
        assert_eq!(t.daily_budget, None);
        assert_eq!(t.free_times, vec![FreeTime::Saturday, FreeTime::Sunday]);
    }

    #[test]
    fn is_public_must_be_a_json_boolean() {
        assert_eq!(parse_settings(&obj(json!({ "isPublic": true }))), Ok(true));
        for bad in [json!("true"), json!(1), json!(null)] {
            assert!(parse_settings(&obj(json!({ "isPublic": bad }))).is_err());
        }
        assert!(parse_settings(&obj(json!({}))).is_err());
    }

    #[test]
    fn a_report_needs_a_known_reason_and_a_short_clean_detail() {
        let ok =
            parse_report(&obj(json!({ "reason": "fake_profile", "detail": "  x  " }))).unwrap();
        assert_eq!(ok.reason, ReportReason::FakeProfile);
        assert_eq!(ok.detail.as_deref(), Some("x"));
        let blank = parse_report(&obj(json!({ "reason": "spam", "detail": "   " }))).unwrap();
        assert_eq!(blank.detail, None);
        let errors = parse_report(&obj(
            json!({ "reason": "rude", "detail": "a".repeat(REPORT_DETAIL_MAX + 1) }),
        ))
        .unwrap_err();
        assert_eq!(errors.len(), 2);
        assert!(parse_report(&obj(json!({ "reason": "spam", "detail": "a\u{0}b" }))).is_err());
        assert!(parse_report(&obj(json!({ "reason": "spam", "detail": "a\n\tb" }))).is_ok());
    }

    #[test]
    fn a_search_is_trimmed_and_counted_in_code_points() {
        assert_eq!(parse_search(Some("  Tuấn Kiệt ")), Ok("Tuấn Kiệt".into()));
        assert_eq!(
            parse_search(Some("\u{a0}Tuấn\u{a0}\u{3000} Kiệt")),
            Ok("Tuấn Kiệt".into())
        );
        // The length counts before the inner whitespace collapses.
        let spaced = format!("a{}b", " ".repeat(SEARCH_QUERY_MAX - 1));
        assert!(parse_search(Some(&spaced)).is_err());
        assert!(parse_search(Some("ấn")).is_ok());
        assert!(parse_search(Some(&"ấ".repeat(SEARCH_QUERY_MAX))).is_ok());
        for bad in ["", "   ", " ấ ", "a\u{0}b", "a\nb"] {
            assert!(parse_search(Some(bad)).is_err(), "{bad:?}");
        }
        assert!(parse_search(Some(&"a".repeat(SEARCH_QUERY_MAX + 1))).is_err());
        assert!(parse_search(None).is_err());
    }

    #[test]
    fn codes_serialize_as_the_contract_writes_them() {
        assert_eq!(json!(Reason::FreeTimes), json!("free_times"));
        assert_eq!(
            json!(SuggestionState::NeedsTravelProfile),
            json!("needs-travel-profile")
        );
        assert_eq!(json!(ScoredBy::Rules), json!("rules"));
        assert_eq!(json!(ReportReason::FakeProfile), json!("fake_profile"));
    }
}
