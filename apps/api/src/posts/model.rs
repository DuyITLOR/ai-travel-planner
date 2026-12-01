//! JSON shapes of docs/contract/posts.md (section 3) and the rules of the request bodies.
//! The Zod mirror is `packages/shared/src/posts.ts`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub const POST_BODY_MAX: usize = 2000;
pub const COMMENT_BODY_MAX: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Moment,
    Promo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub id: Uuid,
    pub display_name: String,
    pub is_verified_business: bool,
}

/// `GET /me`: the same three fields.
pub type Profile = Author;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: Uuid,
    pub post_id: Uuid,
    pub body: String,
    pub created_at: String,
    pub author: Author,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Post {
    pub id: Uuid,
    pub kind: Kind,
    pub body: String,
    pub image_path: Option<String>,
    pub created_at: String,
    pub author: Author,
    pub place: Option<PlaceRef>,
    pub like_count: i64,
    pub liked_by_me: bool,
    pub comments: Vec<Comment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MentionedPlace {
    pub id: String,
    pub name: String,
    pub category: String,
    pub district: String,
    pub count: i64,
}

/// A body of `POST /posts` that passed section 4.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPost {
    pub body: String,
    pub kind: Kind,
    pub place_id: Option<String>,
    pub image_path: Option<String>,
}

/// `{ "pointer", "detail" }`, one per broken field.
pub fn field_error(pointer: &str, detail: &str) -> Value {
    json!({ "pointer": pointer, "detail": detail })
}

fn text(obj: &Map<String, Value>, max: usize, errors: &mut Vec<Value>) -> Option<String> {
    match obj.get("body") {
        None | Some(Value::Null) => {
            errors.push(field_error("/body", "is required"));
            None
        }
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.is_empty() {
                errors.push(field_error("/body", "must not be empty"));
                None
            } else if s.chars().count() > max {
                errors.push(field_error(
                    "/body",
                    &format!("must be at most {max} characters"),
                ));
                None
            } else {
                Some(s.to_string())
            }
        }
        Some(_) => {
            errors.push(field_error("/body", "must be a string"));
            None
        }
    }
}

/// `p` and three digits, like the `places.id` check.
pub fn is_place_id(s: &str) -> bool {
    s.len() == 4 && s.starts_with('p') && s[1..].bytes().all(|b| b.is_ascii_digit())
}

/// `<user>/<uuid>.<jpg|png|webp>`, lower case: the name the web gives an upload.
pub fn is_own_image_path(user: Uuid, path: &str) -> bool {
    let Some((folder, file)) = path.split_once('/') else {
        return false;
    };
    let Some((name, ext)) = file.rsplit_once('.') else {
        return false;
    };
    folder == user.to_string()
        && name.len() == 36
        && Uuid::parse_str(name).is_ok()
        && name == name.to_ascii_lowercase()
        && matches!(ext, "jpg" | "png" | "webp")
}

/// Section 4.2. Every broken field is reported, not just the first.
pub fn parse_new_post(user: Uuid, obj: &Map<String, Value>) -> Result<NewPost, Vec<Value>> {
    let mut errors = Vec::new();
    let body = text(obj, POST_BODY_MAX, &mut errors);

    let kind = match obj.get("kind") {
        None | Some(Value::Null) => Some(Kind::Moment),
        Some(Value::String(s)) if s == "moment" => Some(Kind::Moment),
        Some(Value::String(s)) if s == "promo" => Some(Kind::Promo),
        Some(_) => {
            errors.push(field_error("/kind", "must be \"moment\" or \"promo\""));
            None
        }
    };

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

    let image_path = match obj.get("imagePath") {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(s)) if is_own_image_path(user, s) => Some(Some(s.clone())),
        Some(_) => {
            errors.push(field_error(
                "/imagePath",
                "must be null or \"<your user id>/<uuid>.<jpg|png|webp>\"",
            ));
            None
        }
    };

    match (body, kind, place_id, image_path) {
        (Some(body), Some(kind), Some(place_id), Some(image_path)) if errors.is_empty() => {
            Ok(NewPost {
                body,
                kind,
                place_id,
                image_path,
            })
        }
        _ => Err(errors),
    }
}

/// Section 4.5.
pub fn parse_comment(obj: &Map<String, Value>) -> Result<String, Vec<Value>> {
    let mut errors = Vec::new();
    text(obj, COMMENT_BODY_MAX, &mut errors).ok_or(errors)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: Uuid = Uuid::from_u128(0x6f1c);

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn defaults_and_trim() {
        let p = parse_new_post(ME, &obj(json!({ "body": "  Chào  " }))).unwrap();
        assert_eq!(
            p,
            NewPost {
                body: "Chào".into(),
                kind: Kind::Moment,
                place_id: None,
                image_path: None
            }
        );
    }

    #[test]
    fn reports_every_broken_field() {
        let errors = parse_new_post(
            ME,
            &obj(json!({ "body": " ", "kind": "ad", "placeId": "x1", "imagePath": "a/b.jpg" })),
        )
        .unwrap_err();
        let pointers: Vec<_> = errors.iter().map(|e| e["pointer"].clone()).collect();
        assert_eq!(
            pointers,
            vec![
                json!("/body"),
                json!("/kind"),
                json!("/placeId"),
                json!("/imagePath")
            ]
        );
    }

    #[test]
    fn body_length_counts_characters_not_bytes() {
        let ok = "ệ".repeat(POST_BODY_MAX);
        assert!(parse_new_post(ME, &obj(json!({ "body": ok }))).is_ok());
        let long = "ệ".repeat(POST_BODY_MAX + 1);
        assert!(parse_new_post(ME, &obj(json!({ "body": long }))).is_err());
    }

    #[test]
    fn image_must_be_in_the_callers_folder() {
        let file = "2222abcd-3333-4444-8555-66666666ef66";
        assert!(is_own_image_path(ME, &format!("{ME}/{file}.jpg")));
        assert!(is_own_image_path(ME, &format!("{ME}/{file}.webp")));
        assert!(!is_own_image_path(ME, &format!("{ME}/{file}.gif")));
        assert!(!is_own_image_path(
            ME,
            &format!("{ME}/{}.jpg", file.to_uppercase())
        ));
        assert!(!is_own_image_path(
            Uuid::from_u128(1),
            &format!("{ME}/{file}.jpg")
        ));
        assert!(!is_own_image_path(ME, &format!("{ME}/../{file}.jpg")));
    }

    #[test]
    fn place_ids() {
        assert!(is_place_id("p001"));
        assert!(!is_place_id("p01"));
        assert!(!is_place_id("P001"));
        assert!(!is_place_id("p00a"));
    }
}
