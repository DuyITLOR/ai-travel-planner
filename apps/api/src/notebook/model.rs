//! The place notebook's domain types, request rules and response views:
//! docs/contract/notebook.md sections 3 and 4.

use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::posts::model::{Author, field_error};

/// Section 4.3 `note`.
pub const NOTE_LEN_MAX: usize = 200;
/// Section 4.4 `body`.
pub const REVIEW_LEN_MAX: usize = 500;
/// Section 4.1: each list of the notebook holds at most this many places, as many as there are.
pub const NOTEBOOK_MAX: i64 = 150;
/// Section 3.4 `reviews`.
pub const REVIEWS_SHOWN: i64 = 20;

// ---------- domain ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedPlace {
    pub place_id: String,
    pub saved_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub rating: u8,
    pub body: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visit {
    pub place_id: String,
    pub visited_at: DateTime<Utc>,
    pub note: Option<String>,
    pub review: Option<Review>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notebook {
    pub saved: Vec<SavedPlace>,
    pub visits: Vec<Visit>,
}

/// A review with its author, as anyone may read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicReview {
    pub review: Review,
    pub author: Author,
}

/// All reviews of one place, counted, and the newest `REVIEWS_SHOWN` of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceReviews {
    pub count: i64,
    pub rating_sum: i64,
    pub latest: Vec<PublicReview>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewInput {
    pub rating: u8,
    pub body: Option<String>,
}

// ---------- request rules (section 4) ----------

/// Exactly `p` and three digits (section 1).
pub fn is_place_id(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 4 && b.first() == Some(&b'p') && b.iter().skip(1).all(u8::is_ascii_digit)
}

/// Sections 4.3 and 4.4 allow newline and tab only; Postgres `text` refuses NUL, which would
/// otherwise turn client input into a 500.
fn has_forbidden_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
}

/// A trimmed string of at most `max` characters without control characters other than newline
/// and tab; absent, `null` or blank is `None`.
fn optional_text(
    obj: &Map<String, Value>,
    name: &str,
    max: usize,
    errors: &mut Vec<Value>,
) -> Option<String> {
    match obj.get(name) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if has_forbidden_control(s) => {
            errors.push(field_error(
                &format!("/{name}"),
                "must not contain control characters other than newline and tab",
            ));
            None
        }
        Some(Value::String(s)) if s.trim().chars().count() <= max => {
            Some(s.trim().to_string()).filter(|s| !s.is_empty())
        }
        Some(_) => {
            errors.push(field_error(
                &format!("/{name}"),
                &format!("must be null or a string of at most {max} characters"),
            ));
            None
        }
    }
}

/// Section 4.3: the check-in's note.
pub fn parse_visit(obj: &Map<String, Value>) -> Result<Option<String>, Vec<Value>> {
    let mut errors = Vec::new();
    let note = optional_text(obj, "note", NOTE_LEN_MAX, &mut errors);
    if errors.is_empty() {
        Ok(note)
    } else {
        Err(errors)
    }
}

/// Section 4.4: a JSON integer 1 to 5 and an optional comment; every broken field is reported.
pub fn parse_review(obj: &Map<String, Value>) -> Result<ReviewInput, Vec<Value>> {
    let mut errors = Vec::new();
    let rating = obj
        .get("rating")
        .and_then(Value::as_u64)
        .filter(|r| (1..=5).contains(r))
        .and_then(|r| u8::try_from(r).ok());
    if rating.is_none() {
        errors.push(field_error("/rating", "must be an integer from 1 to 5"));
    }
    let body = optional_text(obj, "body", REVIEW_LEN_MAX, &mut errors);
    match rating {
        Some(rating) if errors.is_empty() => Ok(ReviewInput { rating, body }),
        _ => Err(errors),
    }
}

// ---------- views (section 3) ----------

fn timestamp(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Section 3.1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedPlaceView {
    pub place_id: String,
    pub saved_at: String,
}

/// Section 3.3.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewView {
    pub rating: u8,
    pub body: Option<String>,
    pub updated_at: String,
}

impl ReviewView {
    pub fn new(review: &Review) -> Self {
        Self {
            rating: review.rating,
            body: review.body.clone(),
            updated_at: timestamp(review.updated_at),
        }
    }
}

/// Section 3.2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisitView {
    pub place_id: String,
    pub visited_at: String,
    pub note: Option<String>,
    pub review: Option<ReviewView>,
}

impl VisitView {
    pub fn new(visit: &Visit) -> Self {
        Self {
            place_id: visit.place_id.clone(),
            visited_at: timestamp(visit.visited_at),
            note: visit.note.clone(),
            review: visit.review.as_ref().map(ReviewView::new),
        }
    }
}

/// Section 4.1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotebookView {
    pub saved: Vec<SavedPlaceView>,
    pub visits: Vec<VisitView>,
}

impl NotebookView {
    pub fn new(notebook: &Notebook) -> Self {
        Self {
            saved: notebook
                .saved
                .iter()
                .map(|s| SavedPlaceView {
                    place_id: s.place_id.clone(),
                    saved_at: timestamp(s.saved_at),
                })
                .collect(),
            visits: notebook.visits.iter().map(VisitView::new).collect(),
        }
    }
}

/// One element of section 3.4 `reviews`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicReviewView {
    pub rating: u8,
    pub body: Option<String>,
    pub updated_at: String,
    pub author: Author,
}

/// Section 3.4.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceReviewsView {
    /// Rounded to one decimal here, on the server; `None` (`null`) without reviews.
    pub average: Option<f64>,
    pub count: i64,
    pub reviews: Vec<PublicReviewView>,
}

/// The mean of `count` ratings summing to `sum`, in tenths, rounded half up. Integer arithmetic,
/// so 4.25 is 4.3 and never 4.2 from a binary fraction.
fn average_tenths(sum: i64, count: i64) -> Option<i64> {
    (count > 0).then(|| (sum.saturating_mul(20).saturating_add(count)) / count.saturating_mul(2))
}

impl PlaceReviewsView {
    pub fn new(reviews: &PlaceReviews) -> Self {
        let average = average_tenths(reviews.rating_sum, reviews.count)
            .and_then(|t| i32::try_from(t).ok())
            .map(|t| f64::from(t) / 10.0);
        Self {
            average,
            count: reviews.count,
            reviews: reviews
                .latest
                .iter()
                .map(|r| PublicReviewView {
                    rating: r.review.rating,
                    body: r.review.body.clone(),
                    updated_at: timestamp(r.review.updated_at),
                    author: r.author.clone(),
                })
                .collect(),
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
    fn place_ids_are_p_and_three_digits() {
        assert!(is_place_id("p001"));
        assert!(is_place_id("p150"));
        for bad in ["p01", "p0001", "P001", "x001", "p00a", "", "p٠٠١"] {
            assert!(!is_place_id(bad), "{bad}");
        }
    }

    #[test]
    fn the_average_is_rounded_to_one_decimal_half_up() {
        assert_eq!(average_tenths(0, 0), None);
        assert_eq!(average_tenths(9, 2), Some(45));
        assert_eq!(average_tenths(17, 4), Some(43));
        assert_eq!(average_tenths(14, 3), Some(47));
        assert_eq!(average_tenths(13, 3), Some(43));
    }

    #[test]
    fn a_rating_must_be_a_json_integer_from_one_to_five() {
        for bad in [
            json!(0),
            json!(6),
            json!(4.5),
            json!("5"),
            json!(null),
            json!(-1),
        ] {
            assert!(parse_review(&obj(json!({ "rating": bad }))).is_err());
        }
        assert!(parse_review(&obj(json!({}))).is_err());
        let ok = parse_review(&obj(json!({ "rating": 5, "body": "  Hay  " }))).unwrap();
        assert_eq!(ok.rating, 5);
        assert_eq!(ok.body.as_deref(), Some("Hay"));
    }

    #[test]
    fn a_blank_note_is_none() {
        assert_eq!(parse_visit(&obj(json!({ "note": "   " }))), Ok(None));
        assert_eq!(parse_visit(&obj(json!({}))), Ok(None));
        assert!(parse_visit(&obj(json!({ "note": 5 }))).is_err());
    }

    #[test]
    fn control_characters_other_than_newline_and_tab_are_refused() {
        for bad in ["a\u{0}b", "a\u{7}b", "a\rb", "a\u{7f}b", "a\u{85}b"] {
            assert!(
                parse_visit(&obj(json!({ "note": bad }))).is_err(),
                "{bad:?}"
            );
        }
        assert_eq!(
            parse_visit(&obj(json!({ "note": "a\n\tb" }))),
            Ok(Some("a\n\tb".to_string()))
        );
    }
}
