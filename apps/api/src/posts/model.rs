//! JSON shapes of docs/contract/posts.md (section 3) and the rules of the request bodies.
//! The Zod mirror is `packages/shared/src/posts.ts`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub const POST_BODY_MAX: usize = 2000;
pub const COMMENT_BODY_MAX: usize = 500;
/// Section 4.2: at most this many images per post.
pub const POST_IMAGES_MAX: usize = 4;
/// Section 4.2: a shared journey has this many places.
pub const JOURNEY_MIN: usize = 2;
pub const JOURNEY_MAX: usize = 200;
/// Section 4.9.
pub const DISPLAY_NAME_MAX: usize = 40;
pub const BIO_MAX: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Moment,
    Promo,
}

/// Where an admin's review of a promo post or a business application stands
/// (section 3 `status`, docs/contract/admin.md 4.0). A moment post is always `Approved`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewStatus {
    Pending,
    Approved,
    Rejected,
}

impl ReviewStatus {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "approved" => Some(Self::Approved),
            "rejected" => Some(Self::Rejected),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub id: Uuid,
    pub display_name: String,
    /// Path in the `avatars` bucket.
    pub avatar_path: Option<String>,
    pub is_verified_business: bool,
}

/// `GET /me`, `PATCH /me`: Author plus `bio`, `isAdmin` and `isObserver`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: Uuid,
    pub display_name: String,
    pub bio: Option<String>,
    pub avatar_path: Option<String>,
    pub is_verified_business: bool,
    /// Set only by SQL (docs/contract/admin.md).
    pub is_admin: bool,
    /// Read-only access to admin.md 5.13-5.18; set only by SQL, independent of `is_admin`.
    pub is_observer: bool,
}

impl Profile {
    /// How this person appears on posts and comments.
    pub fn author(&self) -> Author {
        Author {
            id: self.id,
            display_name: self.display_name.clone(),
            avatar_path: self.avatar_path.clone(),
            is_verified_business: self.is_verified_business,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceRef {
    pub id: String,
    pub name: String,
}

/// One place of a shared journey. No visit time and no note: the notebook is private.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JourneyStop {
    pub id: String,
    pub name: String,
    pub district: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Journey {
    /// At least [`JOURNEY_MIN`], in the order the author sent them.
    pub stops: Vec<JourneyStop>,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Post {
    pub id: Uuid,
    pub kind: Kind,
    /// Others only ever see `Approved` posts (section 4.10).
    pub status: ReviewStatus,
    /// The admin's reason, only for the author of a `Rejected` post (section 3); an admin
    /// always sees it (docs/contract/admin.md 5.0).
    pub review_note: Option<String>,
    pub body: String,
    /// 0–4 paths in the `post-images` bucket, in the order they were posted.
    pub image_paths: Vec<String>,
    /// Legacy: the first of `image_paths`, kept for older clients.
    pub image_path: Option<String>,
    pub created_at: String,
    pub author: Author,
    pub place: Option<PlaceRef>,
    pub journey: Option<Journey>,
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
    /// Distinct paths in the caller's folder, at most [`POST_IMAGES_MAX`].
    pub image_paths: Vec<String>,
    /// Empty, or [`JOURNEY_MIN`] to [`JOURNEY_MAX`] distinct place ids. The store checks that
    /// the author has checked in at each.
    pub journey_place_ids: Vec<String>,
}

/// A body of `PATCH /me` that passed section 4.9. `None` leaves the field as it is;
/// `Some(None)` clears it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileUpdate {
    pub display_name: Option<String>,
    pub bio: Option<Option<String>>,
    pub avatar_path: Option<Option<String>>,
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

/// `<user>/<uuid>.<jpg|png|webp>`, lower case: the name the web gives an upload, post image
/// or avatar alike.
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

    let image_paths = image_paths(user, obj, &mut errors);
    let journey = journey_place_ids(obj, &mut errors);

    match (body, kind, place_id, image_paths, journey) {
        (Some(body), Some(kind), Some(place_id), Some(image_paths), Some(journey_place_ids))
            if errors.is_empty() =>
        {
            Ok(NewPost {
                body,
                kind,
                place_id,
                image_paths,
                journey_place_ids,
            })
        }
        _ => Err(errors),
    }
}

/// `journeyPlaceIds` (section 4.2): the list at `/journeyPlaceIds`, one malformed id at
/// `/journeyPlaceIds/<index>`. `None` means the error is in `errors`.
fn journey_place_ids(obj: &Map<String, Value>, errors: &mut Vec<Value>) -> Option<Vec<String>> {
    let items = match obj.get("journeyPlaceIds") {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(Value::Array(items)) if items.is_empty() => return Some(Vec::new()),
        Some(Value::Array(items)) => items,
        Some(_) => {
            errors.push(field_error(
                "/journeyPlaceIds",
                "must be an array of place ids",
            ));
            return None;
        }
    };
    if !(JOURNEY_MIN..=JOURNEY_MAX).contains(&items.len()) {
        errors.push(field_error(
            "/journeyPlaceIds",
            &format!("must hold {JOURNEY_MIN} to {JOURNEY_MAX} place ids"),
        ));
        return None;
    }
    let before = errors.len();
    let mut ids: Vec<String> = Vec::with_capacity(items.len());
    let mut repeated = false;
    for (i, item) in items.iter().enumerate() {
        match item {
            Value::String(s) if is_place_id(s) => {
                repeated |= ids.contains(s);
                ids.push(s.clone());
            }
            _ => errors.push(field_error(
                &format!("/journeyPlaceIds/{i}"),
                "must be a place id such as \"p001\"",
            )),
        }
    }
    if repeated {
        errors.push(field_error("/journeyPlaceIds", "must not repeat a place"));
    }
    (errors.len() == before).then_some(ids)
}

const IMAGE_PATH_RULE: &str = "must be \"<your user id>/<uuid>.<jpg|png|webp>\"";

/// `imagePaths`, or the legacy `imagePath` as a one-element list (section 4.2).
/// Pointers: the whole list at `/imagePaths`, one path at `/imagePaths/<index>`,
/// the legacy field (also when both are sent) at `/imagePath`.
fn image_paths(
    user: Uuid,
    obj: &Map<String, Value>,
    errors: &mut Vec<Value>,
) -> Option<Vec<String>> {
    let list = match obj.get("imagePaths") {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(items)) if items.len() > POST_IMAGES_MAX => {
            errors.push(field_error(
                "/imagePaths",
                &format!("must hold at most {POST_IMAGES_MAX} paths"),
            ));
            None
        }
        Some(Value::Array(items)) => {
            let mut paths = Vec::with_capacity(items.len());
            let mut ok = true;
            for (i, item) in items.iter().enumerate() {
                match item {
                    Value::String(s) if is_own_image_path(user, s) => paths.push(s.clone()),
                    _ => {
                        errors.push(field_error(&format!("/imagePaths/{i}"), IMAGE_PATH_RULE));
                        ok = false;
                    }
                }
            }
            let distinct = items
                .iter()
                .enumerate()
                .all(|(i, a)| items[..i].iter().all(|b| a != b));
            if !distinct {
                errors.push(field_error("/imagePaths", "must not repeat a path"));
            }
            (ok && distinct).then_some(paths)
        }
        Some(_) => {
            errors.push(field_error("/imagePaths", "must be an array of paths"));
            None
        }
    };
    let sent_list = obj
        .get("imagePaths")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());

    let legacy = match obj.get("imagePath") {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(s)) if sent_list && !s.is_empty() => {
            errors.push(field_error(
                "/imagePath",
                "send imagePaths or imagePath, not both",
            ));
            None
        }
        Some(Value::String(s)) if is_own_image_path(user, s) => Some(Some(s.clone())),
        Some(_) => {
            errors.push(field_error(
                "/imagePath",
                "must be null or \"<your user id>/<uuid>.<jpg|png|webp>\"",
            ));
            None
        }
    };

    // A `None` means the error is already in `errors`.
    let (list, legacy) = (list?, legacy?);
    Some(match legacy {
        Some(one) if list.is_empty() => vec![one],
        _ => list,
    })
}

/// Section 4.9. Every broken field is reported, not just the first.
pub fn parse_profile_update(
    user: Uuid,
    obj: &Map<String, Value>,
) -> Result<ProfileUpdate, Vec<Value>> {
    let mut errors = Vec::new();
    let mut update = ProfileUpdate::default();

    match obj.get("displayName") {
        None => {}
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.is_empty() {
                errors.push(field_error("/displayName", "must not be empty"));
            } else if s.chars().count() > DISPLAY_NAME_MAX {
                errors.push(field_error(
                    "/displayName",
                    &format!("must be at most {DISPLAY_NAME_MAX} characters"),
                ));
            } else {
                update.display_name = Some(s.to_string());
            }
        }
        Some(_) => errors.push(field_error("/displayName", "must be a string")),
    }

    match obj.get("bio") {
        None => {}
        Some(Value::Null) => update.bio = Some(None),
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.chars().count() > BIO_MAX {
                errors.push(field_error(
                    "/bio",
                    &format!("must be at most {BIO_MAX} characters"),
                ));
            } else {
                update.bio = Some((!s.is_empty()).then(|| s.to_string()));
            }
        }
        Some(_) => errors.push(field_error("/bio", "must be null or a string")),
    }

    match obj.get("avatarPath") {
        None => {}
        Some(Value::Null) => update.avatar_path = Some(None),
        Some(Value::String(s)) if is_own_image_path(user, s) => {
            update.avatar_path = Some(Some(s.clone()));
        }
        Some(_) => errors.push(field_error(
            "/avatarPath",
            "must be null or \"<your user id>/<uuid>.<jpg|png|webp>\"",
        )),
    }

    if errors.is_empty() {
        Ok(update)
    } else {
        Err(errors)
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
                image_paths: vec![],
                journey_place_ids: vec![]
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
