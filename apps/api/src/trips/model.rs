//! Trips, their members and the JSON shapes of docs/contract/trips.md sections 3 and 4.

use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::posts::model::field_error;

/// Largest amount a JavaScript client reads exactly: 2^53 - 1 (contract section 1).
pub const MAX_VND: i64 = 9_007_199_254_740_991;
/// Contract section 3: `name` is 1-80 characters once trimmed.
pub const NAME_MAX_CHARS: usize = 80;
/// Contract 4.7: an invite token is a string of 1-100 characters. Real ones are 43.
pub const TOKEN_MAX_CHARS: usize = 100;
/// Contract section 3: a trip has at most 8 members (the database checks it in `join_trip`).
pub const MAX_MEMBERS: usize = 8;
/// Contract 4.2: `GET /trips` returns at most this many trips.
pub const LIST_LIMIT: i64 = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub user_id: Uuid,
    pub display_name: String,
    /// `profiles.avatar_path`: the picture's path in the public `avatars` bucket.
    pub avatar_path: Option<String>,
    pub cap_vnd: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invite {
    pub token: String,
    pub expires_at: DateTime<Utc>,
}

/// One trip as its members see it. `invite` is `None` once the link has expired.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trip {
    pub id: Uuid,
    pub name: String,
    pub owner_id: Uuid,
    pub budget_vnd: i64,
    /// In the order they joined, the owner first.
    pub members: Vec<Member>,
    pub invite: Option<Invite>,
    pub created_at: DateTime<Utc>,
}

impl Trip {
    pub fn is_member(&self, user: Uuid) -> bool {
        self.members.iter().any(|m| m.user_id == user)
    }

    /// The smallest cap any member set: the per-person limit of the validator.
    pub fn lowest_cap_vnd(&self) -> Option<i64> {
        self.members.iter().filter_map(|m| m.cap_vnd).min()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTrip {
    pub name: String,
    pub budget_vnd: i64,
}

/// At least one of the two is `Some` (contract 4.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TripPatch {
    pub name: Option<String>,
    pub budget_vnd: Option<i64>,
}

// ---------- parsing (contract 4.1, 4.4, 4.5, 4.7) ----------

fn name(value: Option<&Value>, errors: &mut Vec<Value>) -> Option<String> {
    let Some(Value::String(raw)) = value else {
        errors.push(field_error(
            "/name",
            "is required and must be a string of 1 to 80 characters",
        ));
        return None;
    };
    let trimmed = raw.trim();
    let chars = trimmed.chars().count();
    if !(1..=NAME_MAX_CHARS).contains(&chars) {
        errors.push(field_error(
            "/name",
            "must be 1 to 80 characters without the spaces at both ends",
        ));
        return None;
    }
    // Contract 4.1: a NUL would reach Postgres, which refuses it in `text` (500 before).
    // `char::is_control` is exactly U+0000-U+001F and U+007F-U+009F.
    if trimmed.chars().any(char::is_control) {
        errors.push(field_error("/name", "must not contain control characters"));
        return None;
    }
    Some(trimmed.to_string())
}

/// An integer amount 0..=2^53-1. `1.5`, `"100"` and `null` are refused.
fn amount(value: Option<&Value>) -> Option<i64> {
    value
        .and_then(Value::as_i64)
        .filter(|n| (0..=MAX_VND).contains(n))
}

fn budget(value: Option<&Value>, errors: &mut Vec<Value>) -> Option<i64> {
    let parsed = amount(value);
    if parsed.is_none() {
        errors.push(field_error(
            "/budgetVnd",
            "must be an integer from 0 to 9007199254740991",
        ));
    }
    parsed
}

/// `POST /trips`: every bad field at once, in the order of the table of 4.1.
pub fn parse_new_trip(obj: &Map<String, Value>) -> Result<NewTrip, Vec<Value>> {
    let mut errors = Vec::new();
    let name = name(obj.get("name"), &mut errors);
    let budget_vnd = budget(obj.get("budgetVnd"), &mut errors);
    match (name, budget_vnd) {
        (Some(name), Some(budget_vnd)) if errors.is_empty() => Ok(NewTrip { name, budget_vnd }),
        _ => Err(errors),
    }
}

/// `PATCH /trips/{tripId}`: the fields that are present follow 4.1; one must be present.
pub fn parse_patch(obj: &Map<String, Value>) -> Result<TripPatch, Vec<Value>> {
    let has_name = obj.contains_key("name");
    let has_budget = obj.contains_key("budgetVnd");
    if !has_name && !has_budget {
        return Err(vec![field_error(
            "",
            "must contain name, budgetVnd or both",
        )]);
    }
    let mut errors = Vec::new();
    let name = has_name
        .then(|| name(obj.get("name"), &mut errors))
        .flatten();
    let budget_vnd = has_budget
        .then(|| budget(obj.get("budgetVnd"), &mut errors))
        .flatten();
    if errors.is_empty() {
        Ok(TripPatch { name, budget_vnd })
    } else {
        Err(errors)
    }
}

/// `PUT .../cap`: `null` clears the cap; a missing member is an error, not a clear.
pub fn parse_cap(obj: &Map<String, Value>) -> Result<Option<i64>, Vec<Value>> {
    match obj.get("capVnd") {
        Some(Value::Null) => Ok(None),
        value => amount(value).map(Some).ok_or_else(|| {
            vec![field_error(
                "/capVnd",
                "must be null or an integer from 0 to 9007199254740991",
            )]
        }),
    }
}

/// `POST /trips/join`.
pub fn parse_join_token(obj: &Map<String, Value>) -> Result<String, Vec<Value>> {
    match obj.get("token") {
        Some(Value::String(t))
            if (1..=TOKEN_MAX_CHARS).contains(&t.len())
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') =>
        {
            Ok(t.clone())
        }
        _ => Err(vec![field_error(
            "/token",
            "must be 1 to 100 base64url characters (A-Z, a-z, 0-9, - and _)",
        )]),
    }
}

/// `PUT /trips/{tripId}/owner` (4.9): the member who becomes the owner.
pub fn parse_owner(obj: &Map<String, Value>) -> Result<Uuid, Vec<Value>> {
    match obj.get("userId") {
        Some(Value::String(id)) if id.len() == 36 => Uuid::parse_str(id).ok(),
        _ => None,
    }
    .ok_or_else(|| vec![field_error("/userId", "must be a hyphenated UUID")])
}

// ---------- views (contract section 3) ----------

fn timestamp(t: &DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberView {
    user_id: Uuid,
    display_name: String,
    avatar_path: Option<String>,
    cap_vnd: Option<i64>,
    is_owner: bool,
    is_me: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteView {
    token: String,
    expires_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TripView {
    id: Uuid,
    name: String,
    owner_id: Uuid,
    budget_vnd: i64,
    lowest_cap_vnd: Option<i64>,
    members: Vec<MemberView>,
    invite: Option<InviteView>,
    created_at: String,
}

impl TripView {
    /// `caller` decides `isMe`; everything else is the same for every member.
    pub fn new(trip: &Trip, caller: Uuid) -> Self {
        Self {
            id: trip.id,
            name: trip.name.clone(),
            owner_id: trip.owner_id,
            budget_vnd: trip.budget_vnd.clamp(0, MAX_VND),
            lowest_cap_vnd: trip.lowest_cap_vnd().map(|c| c.clamp(0, MAX_VND)),
            members: trip
                .members
                .iter()
                .map(|m| MemberView {
                    user_id: m.user_id,
                    display_name: m.display_name.clone(),
                    avatar_path: m.avatar_path.clone(),
                    cap_vnd: m.cap_vnd.map(|c| c.clamp(0, MAX_VND)),
                    is_owner: m.user_id == trip.owner_id,
                    is_me: m.user_id == caller,
                })
                .collect(),
            invite: trip.invite.as_ref().map(|i| InviteView {
                token: i.token.clone(),
                expires_at: timestamp(&i.expires_at),
            }),
            created_at: timestamp(&trip.created_at),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct TripListView {
    trips: Vec<TripView>,
}

impl TripListView {
    pub fn new(trips: &[Trip], caller: Uuid) -> Self {
        Self {
            trips: trips.iter().map(|t| TripView::new(t, caller)).collect(),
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
    fn a_name_is_trimmed_and_counted_in_characters() {
        let t = parse_new_trip(&obj(
            json!({ "name": format!(" {} ", "ệ".repeat(80)), "budgetVnd": 0 }),
        ));
        assert_eq!(t.map(|t| t.name.chars().count()), Ok(80));
    }

    #[test]
    fn a_patch_keeps_absent_fields() {
        assert_eq!(
            parse_patch(&obj(json!({ "budgetVnd": 5 }))),
            Ok(TripPatch {
                name: None,
                budget_vnd: Some(5)
            })
        );
    }

    #[test]
    fn a_null_cap_clears_and_a_missing_one_is_an_error() {
        assert_eq!(parse_cap(&obj(json!({ "capVnd": null }))), Ok(None));
        assert!(parse_cap(&obj(json!({}))).is_err());
    }
}
