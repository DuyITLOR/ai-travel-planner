//! Direct messages' domain types, request rules and response views: docs/contract/messages.md
//! sections 3 and 4. The Zod mirror is `packages/shared/src/messages.ts`.

use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::posts::model::field_error;

/// Section 4.3 `body`, in Unicode code points: the same limit as the `char_length` check of
/// `direct_messages.body`, so no accepted body can reach that check and fail as a 500.
pub const BODY_MAX_CHARS: usize = 1000;
/// Section 4.1 and 4.2: the most conversations listed, and messages per page.
pub const PAGE_SIZE: usize = 50;
/// Section 4.2 `before`: ids a JavaScript client reads exactly.
pub const MAX_ID: i64 = 9_007_199_254_740_991;

// ---------- domain ----------

/// Section 3.1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub user_id: Uuid,
    pub display_name: String,
    pub avatar_path: Option<String>,
}

/// Section 3.2 `tripInvite`: what the database copied from the trip when it was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteSnapshot {
    /// `None` once the trip is deleted.
    pub trip_id: Option<Uuid>,
    pub trip_name: String,
    pub token: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Text(String),
    TripInvite(InviteSnapshot),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub id: i64,
    pub sender_id: Uuid,
    pub content: Content,
    pub created_at: DateTime<Utc>,
}

/// Section 3.3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    pub peer: Peer,
    pub last_message: Message,
}

/// Section 4.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thread {
    pub peer: Peer,
    /// Oldest first.
    pub messages: Vec<Message>,
    pub has_more: bool,
}

// ---------- request rules (section 4) ----------

/// Section 4.3 allows newline only; Postgres `text` refuses NUL, which would otherwise turn client
/// input into a 500.
fn has_forbidden_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control() && c != '\n')
}

/// Section 4.3: the trimmed body.
pub fn parse_text(obj: &Map<String, Value>) -> Result<String, Vec<Value>> {
    let Some(raw) = obj.get("body").and_then(Value::as_str) else {
        return Err(vec![field_error("/body", "must be a string")]);
    };
    let body = raw.trim();
    if has_forbidden_control(body) {
        return Err(vec![field_error(
            "/body",
            "must not contain control characters other than newline",
        )]);
    }
    let chars = body.chars().count();
    if chars == 0 || chars > BODY_MAX_CHARS {
        return Err(vec![field_error(
            "/body",
            &format!("must be 1 to {BODY_MAX_CHARS} characters after trimming"),
        )]);
    }
    Ok(body.to_string())
}

/// Section 4.4: `tripId`, the hyphenated 36-character form only.
pub fn parse_invite(obj: &Map<String, Value>) -> Result<Uuid, Vec<Value>> {
    obj.get("tripId")
        .and_then(Value::as_str)
        .filter(|s| s.len() == 36)
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| vec![field_error("/tripId", "must be a hyphenated UUID")])
}

/// Section 4.2 `before`: digits only, 1 to `MAX_ID`.
pub fn parse_before(raw: Option<&str>) -> Result<Option<i64>, Vec<Value>> {
    let Some(raw) = raw else { return Ok(None) };
    raw.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| raw.parse::<i64>().ok())
        .flatten()
        .filter(|n| (1..=MAX_ID).contains(n))
        .map(Some)
        .ok_or_else(|| {
            vec![field_error(
                "/before",
                &format!("must be an integer from 1 to {MAX_ID}"),
            )]
        })
}

// ---------- views (section 3) ----------

fn timestamp(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Section 3.1.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerView {
    pub user_id: Uuid,
    pub display_name: String,
    pub avatar_path: Option<String>,
}

impl PeerView {
    pub fn new(p: &Peer) -> Self {
        Self {
            user_id: p.user_id,
            display_name: p.display_name.clone(),
            avatar_path: p.avatar_path.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    Text,
    TripInvite,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TripInviteView {
    pub trip_id: Option<Uuid>,
    pub trip_name: String,
    pub token: String,
}

/// Section 3.2. `isMine` is computed for `caller`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageView {
    pub id: i64,
    pub sender_id: Uuid,
    pub is_mine: bool,
    pub kind: MessageKind,
    pub body: Option<String>,
    pub trip_invite: Option<TripInviteView>,
    pub created_at: String,
}

impl MessageView {
    pub fn new(m: &Message, caller: Uuid) -> Self {
        let (kind, body, trip_invite) = match &m.content {
            Content::Text(text) => (MessageKind::Text, Some(text.clone()), None),
            Content::TripInvite(i) => (
                MessageKind::TripInvite,
                None,
                Some(TripInviteView {
                    trip_id: i.trip_id,
                    trip_name: i.trip_name.clone(),
                    token: i.token.clone(),
                }),
            ),
        };
        Self {
            id: m.id,
            sender_id: m.sender_id,
            is_mine: m.sender_id == caller,
            kind,
            body,
            trip_invite,
            created_at: timestamp(m.created_at),
        }
    }
}

/// Section 3.3.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationView {
    pub user: PeerView,
    pub last_message: MessageView,
}

/// Section 4.1.
#[derive(Debug, Serialize)]
pub struct ConversationsView {
    pub conversations: Vec<ConversationView>,
}

impl ConversationsView {
    pub fn new(list: &[Conversation], caller: Uuid) -> Self {
        Self {
            conversations: list
                .iter()
                .map(|c| ConversationView {
                    user: PeerView::new(&c.peer),
                    last_message: MessageView::new(&c.last_message, caller),
                })
                .collect(),
        }
    }
}

/// Section 4.2.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadView {
    pub user: PeerView,
    pub messages: Vec<MessageView>,
    pub has_more: bool,
}

impl ThreadView {
    pub fn new(t: &Thread, caller: Uuid) -> Self {
        Self {
            user: PeerView::new(&t.peer),
            messages: t
                .messages
                .iter()
                .map(|m| MessageView::new(m, caller))
                .collect(),
            has_more: t.has_more,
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
    fn body_is_trimmed_and_counted_in_code_points() {
        assert_eq!(
            parse_text(&obj(json!({ "body": "  chào\nbạn  " }))),
            Ok("chào\nbạn".into())
        );
        let max = "ạ".repeat(BODY_MAX_CHARS);
        assert_eq!(parse_text(&obj(json!({ "body": max }))), Ok(max.clone()));
        let over = format!("{max}a");
        assert!(parse_text(&obj(json!({ "body": over }))).is_err());
    }

    #[test]
    fn body_refuses_blank_non_strings_and_control_characters() {
        for bad in [
            json!("   "),
            json!(""),
            json!(1),
            json!(null),
            json!("a\u{0}b"),
            json!("a\tb"),
            json!("a\u{85}b"),
        ] {
            assert!(parse_text(&obj(json!({ "body": bad }))).is_err(), "{bad}");
        }
        assert!(parse_text(&obj(json!({}))).is_err());
    }

    #[test]
    fn trip_id_is_the_hyphenated_form_only() {
        let id = Uuid::from_u128(7);
        assert_eq!(
            parse_invite(&obj(json!({ "tripId": id.to_string() }))),
            Ok(id)
        );
        for bad in [
            json!(id.simple().to_string()),
            json!(id.braced().to_string()),
            json!(7),
        ] {
            assert!(parse_invite(&obj(json!({ "tripId": bad }))).is_err());
        }
    }

    #[test]
    fn before_is_digits_in_range() {
        assert_eq!(parse_before(None), Ok(None));
        assert_eq!(parse_before(Some("42")), Ok(Some(42)));
        assert_eq!(parse_before(Some("9007199254740991")), Ok(Some(MAX_ID)));
        for bad in ["0", "-1", "+1", "1.5", "", "abc", "9007199254740992", " 1"] {
            assert!(parse_before(Some(bad)).is_err(), "{bad}");
        }
    }
}
