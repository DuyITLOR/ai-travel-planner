//! Planning sessions: docs/contract/itineraries.md 4.8 and 3.2 "Phiên lập lịch", read by admins
//! in docs/contract/admin.md 5.17. A session measures one plan from the moment the request is
//! opened to Save. It holds ids, counts and times only: never a name, an email or typed text.

pub mod pg;
pub mod store;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::agent::model::field_error;

/// How the plan was made: the `source` of the itinerary that closed the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Agent,
    Manual,
}

impl Mode {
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

/// One session as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: Uuid,
    pub user: Uuid,
    pub mode: Option<Mode>,
    pub opened_at: DateTime<Utc>,
    pub saved_at: Option<DateTime<Utc>>,
    pub itinerary_id: Option<Uuid>,
    pub conversation_id: Option<Uuid>,
    pub edits: Option<i64>,
    pub checks_with_violations: i64,
    pub violations_seen: i64,
    pub rejected_saves: i64,
    pub violations_blocked: i64,
    pub agent_violations_blocked: i64,
    pub elapsed_ms: Option<i64>,
}

/// What a successful save writes into the session it closes (itineraries.md 3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closing {
    pub mode: Mode,
    pub itinerary_id: Uuid,
    pub conversation_id: Option<Uuid>,
    pub edits: i64,
    pub saved_at: DateTime<Utc>,
    pub agent_violations_blocked: i64,
}

/// A session of admin.md 5.17, with its owner's current display name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedSession {
    pub session: Session,
    pub user_name: Option<String>,
}

/// Milliseconds from `opened` to `saved`, never below 0.
pub fn elapsed_ms(opened: DateTime<Utc>, saved: DateTime<Utc>) -> i64 {
    saved
        .signed_duration_since(opened)
        .num_milliseconds()
        .max(0)
}

/// The body of `POST /plan-sessions` (itineraries.md 4.8): `mode` absent or `null` is none.
pub fn parse_open(obj: &Map<String, Value>) -> Result<Option<Mode>, Vec<Value>> {
    match obj.get("mode") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .and_then(Mode::parse)
            .map(Some)
            .ok_or_else(|| vec![field_error("/mode", "must be agent, manual or null")]),
    }
}

/// The `201` of itineraries.md 4.8.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedView {
    pub id: Uuid,
    pub opened_at: String,
}

impl OpenedView {
    pub fn new(session: &Session) -> Self {
        Self {
            id: session.id,
            opened_at: session
                .opened_at
                .to_rfc3339_opts(SecondsFormat::Millis, true),
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use serde_json::json;

    use super::*;

    #[test]
    fn the_mode_is_agent_manual_or_none() {
        let obj = |v: Value| v.as_object().cloned().unwrap_or_default();
        assert_eq!(parse_open(&obj(json!({}))), Ok(None));
        assert_eq!(parse_open(&obj(json!({ "mode": null }))), Ok(None));
        assert_eq!(
            parse_open(&obj(json!({ "mode": "agent" }))),
            Ok(Some(Mode::Agent))
        );
        assert!(parse_open(&obj(json!({ "mode": "both" }))).is_err());
        assert!(parse_open(&obj(json!({ "mode": 1 }))).is_err());
    }

    #[test]
    fn elapsed_time_is_never_negative() {
        let at = |s: u32| {
            Utc.with_ymd_and_hms(2026, 12, 23, 9, 0, s)
                .single()
                .unwrap()
        };
        assert_eq!(elapsed_ms(at(0), at(3)), 3000);
        assert_eq!(elapsed_ms(at(3), at(0)), 0);
    }
}
