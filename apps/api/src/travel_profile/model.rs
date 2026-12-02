//! The TravelProfile of docs/contract/travel-profile.md (section 3) and the rules of the
//! `PUT` body (section 4.2). The Zod mirror is `packages/shared/src/travelProfile.ts`.

use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::posts::model::field_error;

/// The interest tags, in the contract's order (section 3). The same list is the check
/// constraint of `supabase/migrations/*_create_travel_profiles.sql`; a unit test compares them.
pub const INTERESTS: [&str; 17] = [
    "history",
    "culture",
    "art",
    "architecture",
    "religion",
    "nature",
    "photography",
    "food",
    "street_food",
    "cafe",
    "nightlife",
    "shopping",
    "entertainment",
    "local_life",
    "family",
    "music",
    "view",
];

/// A closed set of codes. Variants are declared in the contract's order, so `ALL` is that
/// order and the derived `Ord` sorts a stored list the way section 3 says it is returned.
macro_rules! codes {
    ($(#[$doc:meta])* $name:ident { $($variant:ident => $code:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
        pub enum $name {
            $(#[serde(rename = $code)] $variant),+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
            pub const CODES: &'static [&'static str] = &[$($code),+];

            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $code),+
                }
            }

            pub fn parse(code: &str) -> Option<Self> {
                match code {
                    $($code => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

codes! {
    /// How many places a day: 3–4, 5–6, 7 or more.
    Pace { Relaxed => "relaxed", Moderate => "moderate", Packed => "packed" }
}

codes! {
    /// A usual spend per day and person, as a **range code**: never used to compute a cost.
    DailyBudget {
        Under300k => "under_300k",
        From300kTo500k => "300k_500k",
        From500kTo1m => "500k_1m",
        Over1m => "over_1m",
    }
}

codes! {
    FreeTime { WeekdayEvening => "weekday_evening", Saturday => "saturday", Sunday => "sunday" }
}

/// A validated `PUT` body: lists are deduplicated and in the contract's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TravelProfileInput {
    pub interests: Vec<&'static str>,
    pub pace: Option<Pace>,
    pub daily_budget: Option<DailyBudget>,
    pub free_times: Vec<FreeTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TravelProfile {
    pub interests: Vec<String>,
    pub pace: Option<Pace>,
    pub daily_budget: Option<DailyBudget>,
    pub free_times: Vec<FreeTime>,
    /// `None` until the user saves for the first time.
    pub updated_at: Option<DateTime<Utc>>,
}

impl TravelProfile {
    /// What `GET` answers before the first save (section 3).
    pub fn empty() -> Self {
        Self {
            interests: Vec::new(),
            pace: None,
            daily_budget: None,
            free_times: Vec::new(),
            updated_at: None,
        }
    }

    pub fn saved(input: TravelProfileInput, at: DateTime<Utc>) -> Self {
        Self {
            interests: input.interests.iter().map(|s| s.to_string()).collect(),
            pace: input.pace,
            daily_budget: input.daily_budget,
            free_times: input.free_times,
            updated_at: Some(at),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TravelProfileView {
    pub interests: Vec<String>,
    pub pace: Option<Pace>,
    pub daily_budget: Option<DailyBudget>,
    pub free_times: Vec<FreeTime>,
    /// RFC 3339, UTC, milliseconds (section 1); `null` before the first save.
    pub updated_at: Option<String>,
}

impl TravelProfileView {
    pub fn new(profile: &TravelProfile) -> Self {
        Self {
            interests: profile.interests.clone(),
            pace: profile.pace,
            daily_budget: profile.daily_budget,
            free_times: profile.free_times.clone(),
            updated_at: profile
                .updated_at
                .map(|t| t.to_rfc3339_opts(SecondsFormat::Millis, true)),
        }
    }
}

/// Interest tags without duplicates and in the contract's order (section 3). A tag this
/// build does not know (the database may learn one first) keeps its place after the known ones.
pub fn in_contract_order(mut interests: Vec<String>) -> Vec<String> {
    interests.sort_by_key(|tag| {
        INTERESTS
            .iter()
            .position(|known| known == tag)
            .unwrap_or(INTERESTS.len())
    });
    interests.dedup();
    interests
}

fn one_of(codes: &[&str]) -> String {
    codes.join(", ")
}

/// A required array of known codes: every bad element is reported at its own index.
/// Returns the positions (in `known`) of the elements, deduplicated and in `known`'s order.
fn code_list(
    obj: &Map<String, Value>,
    name: &str,
    known: &[&str],
    errors: &mut Vec<Value>,
) -> Vec<usize> {
    let pointer = format!("/{name}");
    let items = match obj.get(name) {
        None => {
            errors.push(field_error(&pointer, "is required"));
            return Vec::new();
        }
        Some(Value::Array(items)) => items,
        Some(_) => {
            errors.push(field_error(&pointer, "must be an array"));
            return Vec::new();
        }
    };
    let mut positions = Vec::new();
    for (i, item) in items.iter().enumerate() {
        match item
            .as_str()
            .and_then(|s| known.iter().position(|k| *k == s))
        {
            Some(pos) => positions.push(pos),
            None => errors.push(field_error(
                &format!("{pointer}/{i}"),
                &format!("must be one of {}", one_of(known)),
            )),
        }
    }
    positions.sort_unstable();
    positions.dedup();
    positions
}

/// A required member that is `null` or one known code.
fn code_or_null<T>(
    obj: &Map<String, Value>,
    name: &str,
    known: &[&str],
    parse: fn(&str) -> Option<T>,
    errors: &mut Vec<Value>,
) -> Option<T> {
    let pointer = format!("/{name}");
    match obj.get(name) {
        None => {
            errors.push(field_error(&pointer, "is required"));
            None
        }
        Some(Value::Null) => None,
        Some(value) => {
            let parsed = value.as_str().and_then(parse);
            if parsed.is_none() {
                errors.push(field_error(
                    &pointer,
                    &format!("must be null or one of {}", one_of(known)),
                ));
            }
            parsed
        }
    }
}

/// Section 4.2: all four members are required; every problem is reported at once, in the
/// order of the contract's table. Members the contract does not name are ignored.
pub fn parse_travel_profile(obj: &Map<String, Value>) -> Result<TravelProfileInput, Vec<Value>> {
    let mut errors = Vec::new();
    let interests = code_list(obj, "interests", &INTERESTS, &mut errors);
    let pace = code_or_null(obj, "pace", Pace::CODES, Pace::parse, &mut errors);
    let daily_budget = code_or_null(
        obj,
        "dailyBudget",
        DailyBudget::CODES,
        DailyBudget::parse,
        &mut errors,
    );
    let free_times = code_list(obj, "freeTimes", FreeTime::CODES, &mut errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(TravelProfileInput {
        interests: interests
            .into_iter()
            .filter_map(|i| INTERESTS.get(i).copied())
            .collect(),
        pace,
        daily_budget,
        free_times: free_times
            .into_iter()
            .filter_map(|i| FreeTime::ALL.get(i).copied())
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn parse(body: Value) -> Result<TravelProfileInput, Vec<Value>> {
        parse_travel_profile(body.as_object().expect("an object"))
    }

    fn pointers(errors: &[Value]) -> Vec<&str> {
        errors
            .iter()
            .map(|e| e["pointer"].as_str().expect("a pointer"))
            .collect()
    }

    #[test]
    fn lists_are_deduplicated_and_in_contract_order() {
        let input = parse(json!({
            "interests": ["view", "cafe", "history", "cafe"],
            "pace": "packed",
            "dailyBudget": "500k_1m",
            "freeTimes": ["sunday", "weekday_evening", "sunday"],
        }))
        .expect("a valid body");
        assert_eq!(input.interests, ["history", "cafe", "view"]);
        assert_eq!(input.pace, Some(Pace::Packed));
        assert_eq!(input.daily_budget, Some(DailyBudget::From500kTo1m));
        assert_eq!(
            input.free_times,
            [FreeTime::WeekdayEvening, FreeTime::Sunday]
        );
    }

    #[test]
    fn null_means_not_chosen_and_empty_lists_are_fine() {
        let input = parse(json!({
            "interests": [], "pace": null, "dailyBudget": null, "freeTimes": [],
        }))
        .expect("a valid body");
        assert_eq!(
            input,
            TravelProfileInput {
                interests: vec![],
                pace: None,
                daily_budget: None,
                free_times: vec![],
            }
        );
    }

    #[test]
    fn every_missing_member_is_reported_in_table_order() {
        let errors = parse(json!({})).expect_err("nothing was sent");
        assert_eq!(
            pointers(&errors),
            ["/interests", "/pace", "/dailyBudget", "/freeTimes"]
        );
        assert!(errors.iter().all(|e| e["detail"] == "is required"));
    }

    #[test]
    fn bad_values_are_reported_where_they_are() {
        let errors = parse(json!({
            "interests": ["cafe", "surfing", 7],
            "pace": "sprint",
            "dailyBudget": 300000,
            "freeTimes": "saturday",
        }))
        .expect_err("four members are wrong");
        assert_eq!(
            pointers(&errors),
            [
                "/interests/1",
                "/interests/2",
                "/pace",
                "/dailyBudget",
                "/freeTimes"
            ]
        );
    }

    #[test]
    fn a_null_list_is_not_an_empty_list() {
        let errors = parse(json!({
            "interests": null, "pace": null, "dailyBudget": null, "freeTimes": [],
        }))
        .expect_err("interests must be an array");
        assert_eq!(pointers(&errors), ["/interests"]);
    }

    #[test]
    fn the_view_writes_codes_and_millisecond_time() {
        let at = DateTime::parse_from_rfc3339("2026-12-02T03:15:20.123456Z")
            .expect("a timestamp")
            .to_utc();
        let input = parse(json!({
            "interests": ["street_food"], "pace": "relaxed",
            "dailyBudget": "300k_500k", "freeTimes": ["weekday_evening"],
        }))
        .expect("a valid body");
        let view = serde_json::to_value(TravelProfileView::new(&TravelProfile::saved(input, at)))
            .expect("a view serializes");
        assert_eq!(
            view,
            json!({
                "interests": ["street_food"],
                "pace": "relaxed",
                "dailyBudget": "300k_500k",
                "freeTimes": ["weekday_evening"],
                "updatedAt": "2026-12-02T03:15:20.123Z",
            })
        );
    }

    /// The quoted items that follow `marker` up to the next closing bracket.
    fn list_after(sql: &str, marker: &str) -> Vec<String> {
        let start = sql
            .find(marker)
            .unwrap_or_else(|| panic!("`{marker}` is in the migration"))
            + marker.len();
        let end = sql[start..].find([']', ')']).expect("the list is closed");
        sql[start..start + end]
            .split(',')
            .map(|item| item.trim().trim_matches('\'').to_string())
            .collect()
    }

    /// The database checks the same codes (`23514` otherwise): the two copies must not drift.
    #[test]
    fn codes_match_the_check_constraints_of_the_migration() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../supabase/migrations");
        let file = std::fs::read_dir(dir)
            .expect("supabase/migrations exists")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with("_create_travel_profiles.sql"))
            })
            .expect("the create_travel_profiles migration exists");
        let sql = std::fs::read_to_string(file).expect("the migration is readable");

        assert_eq!(list_after(&sql, "interests <@ array["), INTERESTS);
        assert_eq!(list_after(&sql, "pace in ("), Pace::CODES);
        assert_eq!(list_after(&sql, "daily_budget in ("), DailyBudget::CODES);
        assert_eq!(list_after(&sql, "free_times <@ array["), FreeTime::CODES);
    }
}
