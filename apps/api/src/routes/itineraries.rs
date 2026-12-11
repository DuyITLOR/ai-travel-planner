//! `/itineraries`: docs/contract/itineraries.md. Checks run in the order of its section 4:
//! sign-in, path id, Content-Type, size, JSON, fields, existence, the schedule rules, write.

use axum::{
    body::Body,
    extract::{Path, State, rejection::PathRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;
use uuid::Uuid;

use super::posts::{json_response, read_object, validation};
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
            CheckView, Itinerary, ItineraryInput, ItineraryView, ListView, check_trip, fold_budget,
            parse_check, parse_itinerary, place_ids, trip_dates,
        },
        store::StoreError,
    },
    problem::{Problem, ProblemType},
};

type IdPath = Result<Path<String>, PathRejection>;

fn not_found() -> Problem {
    Problem::new(ProblemType::ItineraryNotFound, "No itinerary with this id.")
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
        StoreError::ProfileNotFound => Problem::new(
            ProblemType::ProfileNotFound,
            "This account has no profile yet. Sign out and sign in again.",
        ),
        // Bad client input is never a 500, even when it is the database that noticed.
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

fn place_problem(err: PlaceStoreError) -> Problem {
    match err {
        PlaceStoreError::Unavailable => unavailable(),
        PlaceStoreError::Internal(msg) => {
            tracing::error!(error = %msg, "reading place data for an itinerary failed");
            Problem::internal()
        }
    }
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

/// 8. An itinerary that breaks a rule is never saved.
fn reject_violations(
    input: &ItineraryInput,
    data: &PlaceData,
    rains: &[Option<Rain>],
) -> Result<(), Problem> {
    let checked = check_trip(&input.request, input.day_count, &input.stops, data, rains);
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

fn view(itinerary: &Itinerary, data: &PlaceData, rains: &[Option<Rain>]) -> ItineraryView {
    ItineraryView::new(itinerary, data, rains)
}

/// The hourly rain of each of `days` for `rain-outdoor`, when the 7-day forecast covers it
/// (docs/contract/agent.md section 4.5). No forecast: the rule does not run.
async fn rains_on(state: &AppState, days: &[String]) -> Vec<Option<Rain>> {
    let briefing = Briefing {
        interests: None,
        weather: state.outlook().await,
    };
    days.iter().map(|day| briefing.rain(day)).collect()
}

/// 4.1 `POST /itineraries/check`
pub async fn check(
    State(state): State<AppState>,
    // 1. Sign-in: `AuthUser` is extracted before the body is looked at.
    AuthUser(_user): AuthUser,
    headers: HeaderMap,
    body: Body,
) -> Response {
    handle_check(state, headers, body)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

async fn handle_check(
    state: AppState,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Problem> {
    // 3. Content-Type, 4. size, 5. JSON.
    let obj = read_object(&headers, body).await?;
    // 6. `request` and `days` (or `stops`).
    let (request, day_count, stops) = parse_check(&obj).map_err(validation)?;
    // 8. The rules; violations are part of the `200`.
    let data = place_data(&state, &place_ids(&stops)).await?;
    let rains = rains_on(&state, &trip_dates(&request.day, day_count)).await;
    let checked = check_trip(&request, day_count, &stops, &data, &rains);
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
    // 3. Content-Type, 4. size, 5. JSON.
    let obj = read_object(&headers, body).await?;
    // 6. The fields.
    let input = parse_itinerary(&obj).map_err(validation)?;
    // 8. The rules.
    let data = place_data(&state, &input.place_ids()).await?;
    let rains = rains_on(&state, &input.dates()).await;
    reject_violations(&input, &data, &rains)?;
    // 9. Write; the store finds out whether the account has a `profiles` row.
    let saved = state
        .itineraries
        .create(user, fold_budget(input))
        .await
        .map_err(to_problem)?;
    let mut res = json_response(StatusCode::CREATED, &view(&saved, &data, &rains));
    if let Ok(location) = HeaderValue::from_str(&format!("/itineraries/{}", saved.id)) {
        res.headers_mut().insert(header::LOCATION, location);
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
    // 7. It exists and is the caller's.
    let itinerary = state.itineraries.get(user, id).await.map_err(to_problem)?;
    let data = place_data(&state, &itinerary.input.place_ids()).await?;
    let rains = rains_on(&state, &itinerary.input.dates()).await;
    Ok(json_response(
        StatusCode::OK,
        &view(&itinerary, &data, &rains),
    ))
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
    // 6. The fields.
    let input = parse_itinerary(&obj).map_err(validation)?;
    // 7. It exists and is the caller's, before the rules say anything about it.
    state.itineraries.get(user, id).await.map_err(to_problem)?;
    // 8. The rules.
    let data = place_data(&state, &input.place_ids()).await?;
    let rains = rains_on(&state, &input.dates()).await;
    reject_violations(&input, &data, &rains)?;
    // 9. Write; the store checks the owner again in the same statement.
    let saved = state
        .itineraries
        .replace(user, id, fold_budget(input))
        .await
        .map_err(to_problem)?;
    Ok(json_response(StatusCode::OK, &view(&saved, &data, &rains)))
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
