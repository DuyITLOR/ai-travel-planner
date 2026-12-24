//! `/itineraries` and `/trips/{tripId}/itineraries`: docs/contract/itineraries.md. Checks run in
//! the order of its section 4: sign-in, path id, Content-Type, size, JSON, fields, existence and
//! the trip, the schedule rules (with the trip's limits), the version, write. A body's `session`
//! goes to `super::sessions` (section 3.2 "Phiên lập lịch") and never decides an answer.

use axum::{
    body::Body,
    extract::{Path, State, rejection::PathRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    posts::{json_response, read_object, validation},
    sessions,
};
use crate::{
    AppState,
    agent::{
        model::{PlaceData, field_error},
        store::StoreError as PlaceStoreError,
        tools::Briefing,
        validator::Rain,
    },
    auth::AuthUser,
    itineraries::{
        model::{
            CheckView, Itinerary, ItineraryInput, ItineraryView, ListView, SessionRef, apply_trip,
            check_trip, fold_budget, no_item, parse_check, parse_itinerary, parse_session,
            parse_version, pinned_missing, place_ids, trip_dates, without_session,
        },
        store::{SaveKey, StoreError},
    },
    problem::{Problem, ProblemType},
    trips::{model::Trip, store::StoreError as TripStoreError},
    weather::HolidayView,
};

type IdPath = Result<Path<String>, PathRejection>;

/// Section 4.2: the header that makes a save into a trip safe to retry.
const IDEMPOTENCY_KEY: &str = "idempotency-key";
/// Section 4.2: the longest `Idempotency-Key`.
const MAX_KEY_LEN: usize = 255;

fn not_found() -> Problem {
    Problem::new(ProblemType::ItineraryNotFound, "No itinerary with this id.")
}

fn trip_not_found() -> Problem {
    Problem::new(
        ProblemType::TripNotFound,
        "No trip with this id among the caller's trips.",
    )
}

fn unavailable() -> Problem {
    Problem::new(
        ProblemType::DatabaseUnavailable,
        "The database is not available right now. Try again later.",
    )
}

fn to_problem(err: StoreError) -> Problem {
    match err {
        StoreError::NotFound => not_found(),
        // `handle_replace` answers a conflict with the stored itinerary; this is a fallback.
        StoreError::Conflict(_) => conflict(),
        StoreError::ProfileNotFound => Problem::new(
            ProblemType::ProfileNotFound,
            "This account has no profile yet. Sign out and sign in again.",
        ),
        // Bad client input is never a 500, even when it is the database that noticed.
        StoreError::TripNotFound => trip_not_found(),
        // Only a race between two saves of one key gets here, and the route reads the key again
        // first; answered as the reuse it is.
        StoreError::KeyTaken => key_reused(),
        StoreError::Rejected => validation(vec![field_error(
            "",
            "contains a value the server cannot store",
        )]),
        StoreError::Unavailable => unavailable(),
        StoreError::Internal(msg) => {
            tracing::error!(error = %msg, "an itinerary request failed");
            Problem::internal()
        }
    }
}

fn conflict() -> Problem {
    Problem::new(
        ProblemType::ItineraryConflict,
        "Someone saved this itinerary after you read it; nothing was saved.",
    )
}

fn key_reused() -> Problem {
    Problem::new(
        ProblemType::IdempotencyKeyReused,
        "This Idempotency-Key was already used to save a different itinerary.",
    )
}

/// Step 2 of section 4.2: no header is no key (refused at step 6 when the body has a `tripId`);
/// one header must be 1 to 255 printable ASCII
/// characters after trimming spaces; two headers are a guess, so refused.
fn idempotency_key(headers: &HeaderMap) -> Result<Option<String>, Problem> {
    let mut keys = headers.get_all(IDEMPOTENCY_KEY).iter();
    let Some(first) = keys.next() else {
        return Ok(None);
    };
    std::str::from_utf8(first.as_bytes())
        .ok()
        .filter(|_| keys.next().is_none())
        .map(|k| k.trim_matches(' '))
        .filter(|k| {
            !k.is_empty()
                && k.len() <= MAX_KEY_LEN
                && k.bytes().all(|b| (0x20..=0x7e).contains(&b))
        })
        .map(|k| Some(k.to_string()))
        .ok_or_else(|| {
            Problem::new(
                ProblemType::IdempotencyKeyMissing,
                "Send at most one Idempotency-Key header of 1 to 255 printable ASCII characters, e.g. a UUID.",
            )
        })
}

/// Step 6 of section 4.2: a body with a `tripId` and no `Idempotency-Key` header.
fn key_required_for_trip() -> Problem {
    Problem::new(
        ProblemType::IdempotencyKeyMissing,
        "Saving into a trip needs an Idempotency-Key header, e.g. a UUID.",
    )
}

/// The saved itinerary of `key`, when the caller already used it: `Ok(Some)` with the same body,
/// `422 idempotency-key-reused` with another one.
async fn replay(state: &AppState, user: Uuid, key: &SaveKey) -> Result<Option<Itinerary>, Problem> {
    let Some((id, fingerprint)) = state
        .itineraries
        .find_by_key(user, &key.key)
        .await
        .map_err(to_problem)?
    else {
        return Ok(None);
    };
    if fingerprint != key.fingerprint {
        return Err(key_reused());
    }
    state
        .itineraries
        .get(user, id)
        .await
        .map(Some)
        .map_err(to_problem)
}

fn place_problem(err: PlaceStoreError) -> Problem {
    match err {
        PlaceStoreError::Unavailable => unavailable(),
        PlaceStoreError::Internal(msg) => {
            tracing::error!(error = %msg, "reading place data for an itinerary failed");
            Problem::internal()
        }
    }
}

fn trip_problem(err: TripStoreError) -> Problem {
    match err {
        TripStoreError::Unavailable => unavailable(),
        TripStoreError::Internal(msg) => {
            tracing::error!(error = %msg, "reading the trip of an itinerary failed");
            Problem::internal()
        }
        // `get` answers only TripNotFound otherwise; anything else still names no trip of
        // the caller's.
        _ => trip_not_found(),
    }
}

/// Step 7: the trip `id`, when the caller is one of its members (section 3.2 "Lưu vào nhóm").
async fn member_trip(state: &AppState, user: Uuid, id: Uuid) -> Result<Trip, Problem> {
    state.trips.get(user, id).await.map_err(trip_problem)
}

/// Step 7, section 3.2 "Lưu vào nhóm": the trip's size, total and caps go into `input` before the
/// rules run, so nothing reaches a group without passing them with the group's limits.
async fn with_trip_limits(
    state: &AppState,
    user: Uuid,
    mut input: ItineraryInput,
) -> Result<ItineraryInput, Problem> {
    if let Some(id) = input.trip_id {
        let trip = member_trip(state, user, id).await?;
        apply_trip(&mut input.request, &trip);
    }
    Ok(input)
}

/// 2. The hyphenated 36-character form only; anything else names no itinerary.
fn parse_id(path: IdPath) -> Result<Uuid, Problem> {
    path.ok()
        .map(|Path(id)| id)
        .filter(|id| id.len() == 36)
        .and_then(|id| Uuid::parse_str(&id).ok())
        .ok_or_else(not_found)
}

/// Places, menus and travel times of `ids`, for the rules and the views.
async fn place_data(state: &AppState, ids: &[String]) -> Result<PlaceData, Problem> {
    if ids.is_empty() {
        return Ok(PlaceData::new(Vec::new(), Vec::new(), Vec::new()));
    }
    let (places, menu, travel) = tokio::try_join!(
        state.places.places(ids),
        state.places.menus(ids),
        state.places.travel_times(ids),
    )
    .map_err(place_problem)?;
    Ok(PlaceData::new(places, menu, travel))
}

/// Section 3.2 "Điểm đã ghim": the pins of every conversation of the body, `conversationId` then
/// each `days[].conversationId`, read from the store (the caller's own conversations only), never
/// from the body. Each pinned id once, in that order. No conversation: no pins.
async fn pinned_of(
    state: &AppState,
    user: Uuid,
    input: &ItineraryInput,
) -> Result<Vec<String>, Problem> {
    let mut conversations: Vec<Uuid> = input.conversation_id.into_iter().collect();
    for id in &input.day_conversations {
        if !conversations.contains(id) {
            conversations.push(*id);
        }
    }
    let mut pinned: Vec<String> = Vec::new();
    for conversation in conversations {
        let pins = state
            .itineraries
            .pinned_ids(user, conversation)
            .await
            .map_err(to_problem)?;
        for id in pins {
            if !pinned.contains(&id) {
                pinned.push(id);
            }
        }
    }
    Ok(pinned)
}

/// Step 8: the places of the itinerary and its pins, then the rules and the pins. An itinerary
/// that breaks a rule or leaves out a pinned place is never saved. The place data is handed back
/// for the response.
async fn check_save(
    state: &AppState,
    user: Uuid,
    input: &ItineraryInput,
) -> Result<(PlaceData, Vec<Option<Rain>>), Problem> {
    let pinned = pinned_of(state, user, input).await?;
    check_with_pins(state, input, &pinned).await
}

/// `check_save` with the pins already read.
async fn check_with_pins(
    state: &AppState,
    input: &ItineraryInput,
    pinned: &[String],
) -> Result<(PlaceData, Vec<Option<Rain>>), Problem> {
    let mut ids = input.place_ids();
    ids.extend(
        pinned
            .iter()
            .filter(|id| !ids.contains(id))
            .cloned()
            .collect::<Vec<_>>(),
    );
    let data = place_data(state, &ids).await?;
    let rains = rains_on(state, &input.dates()).await;
    reject_violations(input, pinned, &data, &rains)?;
    Ok((data, rains))
}

/// 8. An itinerary that breaks a rule, or holds no stop at a pinned place, is never saved.
fn reject_violations(
    input: &ItineraryInput,
    pinned: &[String],
    data: &PlaceData,
    rains: &[Option<Rain>],
) -> Result<(), Problem> {
    // Warnings never block a save, so the holidays are not read here.
    let mut checked = check_trip(
        &input.request,
        input.day_count,
        &input.stops,
        data,
        rains,
        &[],
    );
    // A stop with no item (section 3.2 "Món ở mỗi điểm"), in stop order.
    checked
        .violations
        .extend(no_item(&input.request, input.day_count, &input.stops, data));
    // Last in `violations`, in the order of `pinnedIds` (docs/contract/agent.md section 4.5).
    checked
        .violations
        .extend(pinned_missing(pinned, &input.stops, data));
    if checked.violations.is_empty() {
        return Ok(());
    }
    let n = checked.violations.len();
    let detail = if n == 1 {
        "The itinerary breaks 1 rule; it was not saved.".to_string()
    } else {
        format!("The itinerary breaks {n} rules; it was not saved.")
    };
    Err(Problem::new(ProblemType::PlanRejected, detail)
        .with("violations", json!(checked.violations)))
}

/// The itinerary as `viewer` reads it now: place data, rain and holidays of its days.
async fn view_now(
    state: &AppState,
    itinerary: &Itinerary,
    viewer: Uuid,
) -> Result<ItineraryView, Problem> {
    let data = place_data(state, &itinerary.input.place_ids()).await?;
    let dates = itinerary.input.dates();
    let (rains, holidays) = tokio::join!(rains_on(state, &dates), holidays_on(state, &dates));
    Ok(ItineraryView::new(
        itinerary, viewer, &data, &rains, &holidays,
    ))
}

/// Section 3.2 "Ngày lễ": the public holiday of each of `days`, for any date of the year.
async fn holidays_on(state: &AppState, days: &[String]) -> Vec<Option<HolidayView>> {
    let mut out = Vec::with_capacity(days.len());
    for day in days {
        out.push(state.holiday_on(day).await);
    }
    out
}

/// The hourly rain of each of `days` for `rain-outdoor`, when the 7-day forecast covers it
/// (docs/contract/agent.md section 4.5). No forecast: the rule does not run.
async fn rains_on(state: &AppState, days: &[String]) -> Vec<Option<Rain>> {
    let briefing = Briefing {
        interests: None,
        weather: state.outlook().await,
        ..Briefing::default()
    };
    days.iter().map(|day| briefing.rain(day)).collect()
}

/// 4.1 `POST /itineraries/check`
pub async fn check(
    State(state): State<AppState>,
    // 1. Sign-in: `AuthUser` is extracted before the body is looked at.
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_check(state, user, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

/// Every broken field of both, in the order of section 3.2, the session last.
fn with_session<T>(
    parsed: Result<T, Vec<Value>>,
    session: Result<Option<SessionRef>, Vec<Value>>,
) -> Result<(T, Option<SessionRef>), Problem> {
    match (parsed, session) {
        (Ok(parsed), Ok(session)) => Ok((parsed, session)),
        (parsed, session) => {
            let mut errors = parsed.err().unwrap_or_default();
            errors.extend(session.err().unwrap_or_default());
            Err(validation(errors))
        }
    }
}

async fn handle_check(
    state: AppState,
    user: Uuid,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 3. Content-Type, 4. size, 5. JSON.
    let obj = read_object(&headers, body).await?;
    // 6. `request` and `days` (or `stops`), and the session.
    let ((request, day_count, stops), session) =
        with_session(parse_check(&obj), parse_session(&obj, false))?;
    // 8. The rules; violations are part of the `200`.
    let data = place_data(&state, &place_ids(&stops)).await?;
    let dates = trip_dates(&request.day, day_count);
    let (rains, holidays) = tokio::join!(rains_on(&state, &dates), holidays_on(&state, &dates));
    let checked = check_trip(&request, day_count, &stops, &data, &rains, &holidays);
    sessions::count_check(&state, user, session, checked.violations.len()).await;
    Ok(json_response(StatusCode::OK, &CheckView::new(checked)))
}

/// 4.2 `POST /itineraries`
pub async fn create(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_create(state, user, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_create(
    state: AppState,
    user: Uuid,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2. Idempotency-Key, when there is one.
    let key = idempotency_key(&headers)?;
    // 3. Content-Type, 4. size, 5. JSON.
    let obj = read_object(&headers, body).await?;
    // The session is not part of the save it rides on (section 4.2).
    let key = key.map(|key| SaveKey {
        key,
        fingerprint: without_session(&obj),
    });
    // 6. The fields; then a save into a trip must carry a key, so the same save sent twice never
    // makes two itineraries in the group. The request alone decides this: no store is asked yet.
    let (input, session) = with_session(parse_itinerary(&obj), parse_session(&obj, true))?;
    if input.trip_id.is_some() && key.is_none() {
        return Err(key_required_for_trip());
    }
    // 7. The trip, when there is one: the caller's, and its limits. Only then a stored save is
    // handed back, so someone who left the trip never gets it.
    let input = with_trip_limits(&state, user, input).await?;
    if let Some(key) = &key
        && let Some(saved) = replay(&state, user, key).await?
    {
        return created(&state, user, saved, true).await;
    }
    // 8. The rules and the pins of the conversation.
    if let Err(problem) = check_save(&state, user, &input).await {
        sessions::count_rejected(&state, user, session, &problem).await;
        return Err(problem);
    }
    // 9. Write; the store finds out whether the account has a `profiles` row.
    let saved = match state
        .itineraries
        .create(user, fold_budget(input), key.clone())
        .await
    {
        Ok(saved) => saved,
        // Two saves of one key at once: the other one won; answer as its replay.
        Err(StoreError::KeyTaken) => match &key {
            Some(key) => replay(&state, user, key).await?.ok_or_else(key_reused)?,
            None => return Err(key_reused()),
        },
        Err(e) => return Err(to_problem(e)),
    };
    sessions::close(&state, user, session, &saved).await;
    created(&state, user, saved, false).await
}

/// `201` with the itinerary as the caller sees it now, its `Location`, and
/// `Idempotent-Replayed: true` when it was saved by an earlier request.
async fn created(
    state: &AppState,
    user: Uuid,
    saved: Itinerary,
    replayed: bool,
) -> Result<Response, Problem> {
    let saved = with_trip_view(state, user, saved).await?;
    let mut res = json_response(StatusCode::CREATED, &view_now(state, &saved, user).await?);
    if let Ok(location) = HeaderValue::from_str(&format!("/itineraries/{}", saved.id)) {
        res.headers_mut().insert(header::LOCATION, location);
    }
    if replayed {
        res.headers_mut().insert(
            header::HeaderName::from_static("idempotent-replayed"),
            HeaderValue::from_static("true"),
        );
    }
    Ok(res)
}

/// 4.3 `GET /itineraries`
pub async fn list(State(state): State<AppState>, AuthUser(user): AuthUser) -> Response {
    match state.itineraries.list(user).await {
        Ok(list) => json_response(StatusCode::OK, &ListView::new(&list)),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.4 `GET /itineraries/{id}`
pub async fn read(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: IdPath,
) -> Response {
    handle_read(state, user, path)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_read(state: AppState, user: Uuid, path: IdPath) -> Result<Response, Problem> {
    // 2. The id.
    let id = parse_id(path)?;
    // 7. It exists, and is the caller's or saved into one of the caller's trips.
    let itinerary = state.itineraries.get(user, id).await.map_err(to_problem)?;
    let itinerary = with_trip_view(&state, user, itinerary).await?;
    Ok(json_response(
        StatusCode::OK,
        &view_now(&state, &itinerary, user).await?,
    ))
}

/// Trip change is plan change (section 3.2): a trip's itinerary is shown, and its rules run,
/// with the trip's limits as they are now. A trip the caller can no longer read leaves the
/// itinerary with the amount folded at save.
async fn with_trip_view(
    state: &AppState,
    user: Uuid,
    mut itinerary: Itinerary,
) -> Result<Itinerary, Problem> {
    let Some(id) = itinerary.input.trip_id else {
        return Ok(itinerary);
    };
    match state.trips.get(user, id).await {
        Ok(trip) => apply_trip(&mut itinerary.input.request, &trip),
        Err(TripStoreError::TripNotFound) => {}
        Err(e) => return Err(trip_problem(e)),
    }
    Ok(itinerary)
}

/// 4.5 `PUT /itineraries/{id}`
pub async fn replace(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_replace(state, user, path, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_replace(
    state: AppState,
    user: Uuid,
    path: IdPath,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 2. The id.
    let id = parse_id(path)?;
    // 3. Content-Type, 4. size, 5. JSON.
    let obj = read_object(&headers, body).await?;
    // 6. The fields, the version and the session.
    let version = parse_version(&obj);
    let ((input, version), session) = with_session(
        match (parse_itinerary(&obj), version) {
            (Ok(input), Ok(version)) => Ok((input, version)),
            (input, version) => {
                let mut errors = input.err().unwrap_or_default();
                errors.extend(version.err().unwrap_or_default());
                Err(errors)
            }
        },
        parse_session(&obj, true),
    )?;
    // 7. It exists and the caller can read it: the saver or a member of its trip, who edit it
    // together (section 4.5). Only the saver moves it; a member keeps its conversation and is
    // checked against that conversation's pins, read as the saver reads them.
    let current = state.itineraries.get(user, id).await.map_err(to_problem)?;
    let saver = current.author;
    let input = if saver == user {
        input
    } else {
        if input.trip_id != current.input.trip_id {
            return Err(validation(vec![field_error(
                "/tripId",
                "only the one who saved the itinerary moves it to another trip or out of one",
            )]));
        }
        ItineraryInput {
            conversation_id: current.input.conversation_id,
            day_conversations: Vec::new(),
            ..input
        }
    };
    let input = with_trip_limits(&state, user, input).await?;
    // 8. The rules and the pins of the conversation.
    let checked = match pinned_of(&state, saver, &input).await {
        Ok(pinned) => check_with_pins(&state, &input, &pinned).await,
        Err(problem) => Err(problem),
    };
    if let Err(problem) = checked {
        sessions::count_rejected(&state, user, session, &problem).await;
        return Err(problem);
    }
    // 8a, 9. The version and the write, in one step of the store.
    let saved = match state
        .itineraries
        .replace(user, id, fold_budget(input), version)
        .await
    {
        Ok(saved) => saved,
        Err(StoreError::Conflict(stored)) => {
            let stored = with_trip_view(&state, user, *stored).await?;
            let current = view_now(&state, &stored, user).await?;
            return Err(conflict().with("current", json!(current)));
        }
        Err(e) => return Err(to_problem(e)),
    };
    sessions::close(&state, user, session, &saved).await;
    let saved = with_trip_view(&state, user, saved).await?;
    Ok(json_response(
        StatusCode::OK,
        &view_now(&state, &saved, user).await?,
    ))
}

/// 4.6 `DELETE /itineraries/{id}`
pub async fn delete(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: IdPath,
) -> Response {
    let id = match parse_id(path) {
        Ok(id) => id,
        Err(p) => return p.into_response(),
    };
    match state.itineraries.delete(user, id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => to_problem(e).into_response(),
    }
}

/// 4.7 `GET /trips/{tripId}/itineraries`
pub async fn list_trip(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    path: IdPath,
) -> Response {
    handle_list_trip(state, user, path)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_list_trip(state: AppState, user: Uuid, path: IdPath) -> Result<Response, Problem> {
    // 2. A malformed id names no trip of the caller's (section 4.7).
    let id = parse_id(path).map_err(|_| trip_not_found())?;
    // 7. The caller is a member.
    member_trip(&state, user, id).await?;
    let list = state
        .itineraries
        .list_trip(user, id)
        .await
        .map_err(to_problem)?;
    Ok(json_response(StatusCode::OK, &ListView::new(&list)))
}
