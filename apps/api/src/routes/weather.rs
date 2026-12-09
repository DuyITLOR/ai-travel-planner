//! `GET /weather`, docs/contract/weather.md section 4.1. No sign-in: the data is public.

use axum::{
    Json,
    extract::State,
    response::{IntoResponse, Response},
};

use crate::{
    AppState,
    problem::{Problem, ProblemType},
};

pub async fn weather(State(state): State<AppState>) -> Response {
    // Steps 1 and 2: the cache answers, asks the source, or falls back on the last good answer.
    match state.weather.get().await {
        Ok(view) => Json(view).into_response(),
        Err(e) => {
            tracing::warn!(error = %e, "no forecast to serve");
            Problem::new(
                ProblemType::WeatherUnavailable,
                "The weather forecast cannot be fetched right now. Try again later.",
            )
            .into_response()
        }
    }
}
