//! Where the forecast and the holidays come from (docs/contract/weather.md). A source hands
//! back the upstream's raw body; `weather::parse_forecast` and `weather::parse_holidays` parse
//! and map it, so the tests'
//! `FixedWeatherSource` exercises the same mapping as Open-Meteo and Nager.Date do.

use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

/// Why a source gave no body. Logged, never sent to a client (contract section 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceError(pub String);

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

pub type SourceFuture<'a> = Pin<Box<dyn Future<Output = Result<Vec<u8>, SourceError>> + Send + 'a>>;

pub trait WeatherSource: Send + Sync {
    /// Open-Meteo's daily forecast for the fixed location, 16 days from today (contract section 1).
    fn forecast(&self) -> SourceFuture<'_>;
    /// Nager.Date's public holidays of Vietnam in `year`.
    fn holidays(&self, year: i32) -> SourceFuture<'_>;
}

const FORECAST_URL: &str = "https://api.open-meteo.com/v1/forecast?latitude=10.7769&longitude=106.7009&daily=weather_code,precipitation_probability_max,precipitation_sum,temperature_2m_max,temperature_2m_min&hourly=precipitation_probability&timezone=Asia%2FHo_Chi_Minh&forecast_days=16";
const HOLIDAYS_URL: &str = "https://date.nager.at/api/v3/PublicHolidays";

/// The contract's limit on the upstream: past 5 s it counts as failed (section 2).
pub const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(5);

/// The most an upstream answer may weigh. Sixteen days of five daily series are about 1 KiB
/// and a year of holidays about 3 KiB; a broken upstream cannot fill the api's memory.
pub const MAX_UPSTREAM_BYTES: usize = 256 * 1024;

/// Open-Meteo for the forecast, Nager.Date for the holidays. Neither needs a key.
pub struct OpenMeteoSource {
    /// `None` when the TLS client could not be built; every call then fails as unavailable.
    client: Option<reqwest::Client>,
}

impl OpenMeteoSource {
    /// Builds the client once; sends nothing.
    pub fn new() -> Self {
        // reqwest is built with `rustls-no-provider`: install ring first, as `agent/llm.rs`
        // does. A second install returns Err and is harmless.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .timeout(UPSTREAM_TIMEOUT)
            .build()
            .inspect_err(|e| tracing::error!(error = %e, "building the weather client"))
            .ok();
        Self { client }
    }

    async fn fetch(&self, url: String) -> Result<Vec<u8>, SourceError> {
        let client = self
            .client
            .as_ref()
            .ok_or_else(|| SourceError("the weather client could not be built".into()))?;
        let res = client
            .get(&url)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|e| SourceError(format!("upstream unreachable: {e}")))?;
        let status = res.status();
        if !status.is_success() {
            return Err(SourceError(format!("upstream answered {status}")));
        }
        read_capped(res).await
    }
}

impl Default for OpenMeteoSource {
    fn default() -> Self {
        Self::new()
    }
}

impl WeatherSource for OpenMeteoSource {
    fn forecast(&self) -> SourceFuture<'_> {
        Box::pin(self.fetch(FORECAST_URL.to_string()))
    }

    fn holidays(&self, year: i32) -> SourceFuture<'_> {
        Box::pin(self.fetch(format!("{HOLIDAYS_URL}/{year}/VN")))
    }
}

/// The body, refused once it is over `MAX_UPSTREAM_BYTES`.
async fn read_capped(mut res: reqwest::Response) -> Result<Vec<u8>, SourceError> {
    let too_big = || SourceError(format!("upstream answer over {MAX_UPSTREAM_BYTES} bytes"));
    if res
        .content_length()
        .is_some_and(|n| usize::try_from(n).map_or(true, |n| n > MAX_UPSTREAM_BYTES))
    {
        return Err(too_big());
    }
    let mut out = Vec::new();
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|e| SourceError(format!("reading the upstream answer: {e}")))?
    {
        if out.len().saturating_add(chunk.len()) > MAX_UPSTREAM_BYTES {
            return Err(too_big());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// A source for tests: fixed raw bodies, replaceable between calls, no network. Holidays are
/// answered per year; a year not given is an error, as Nager.Date being down would be.
pub struct FixedWeatherSource {
    forecast: Mutex<Result<Vec<u8>, SourceError>>,
    holidays: Mutex<HashMap<i32, Result<Vec<u8>, SourceError>>>,
    forecast_calls: AtomicUsize,
    holiday_calls: AtomicUsize,
}

impl FixedWeatherSource {
    pub fn new(forecast: Result<Vec<u8>, SourceError>) -> Self {
        Self {
            forecast: Mutex::new(forecast),
            holidays: Mutex::new(HashMap::new()),
            forecast_calls: AtomicUsize::new(0),
            holiday_calls: AtomicUsize::new(0),
        }
    }

    pub fn with_holidays(self, year: i32, body: Result<Vec<u8>, SourceError>) -> Self {
        self.set_holidays(year, body);
        self
    }

    pub fn set_forecast(&self, forecast: Result<Vec<u8>, SourceError>) {
        *self.forecast.lock().unwrap_or_else(|e| e.into_inner()) = forecast;
    }

    pub fn set_holidays(&self, year: i32, body: Result<Vec<u8>, SourceError>) {
        self.holidays
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(year, body);
    }

    /// How many times the forecast was asked for.
    pub fn forecast_calls(&self) -> usize {
        self.forecast_calls.load(Ordering::SeqCst)
    }

    /// How many times holidays were asked for, all years together.
    pub fn holiday_calls(&self) -> usize {
        self.holiday_calls.load(Ordering::SeqCst)
    }
}

impl WeatherSource for FixedWeatherSource {
    fn forecast(&self) -> SourceFuture<'_> {
        self.forecast_calls.fetch_add(1, Ordering::SeqCst);
        let answer = self
            .forecast
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        Box::pin(async move { answer })
    }

    fn holidays(&self, year: i32) -> SourceFuture<'_> {
        self.holiday_calls.fetch_add(1, Ordering::SeqCst);
        let answer = self
            .holidays
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&year)
            .cloned()
            .unwrap_or_else(|| Err(SourceError(format!("no holidays for {year}"))));
        Box::pin(async move { answer })
    }
}
