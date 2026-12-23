//! The 14-day forecast and the holidays of HCMC, `GET /weather` (docs/contract/weather.md):
//! the response view, the mapping of Open-Meteo's and Nager.Date's JSON onto it (section 3),
//! and the cache that keeps the last good 16 days and slices 14 from today on every answer
//! (section 1, section 4.1).

pub mod source;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, TimeDelta, Utc};
use serde::Serialize;
use serde_json::Value;
use tokio::time::timeout;

use self::source::{UPSTREAM_TIMEOUT, WeatherSource};

/// Days in every answer (contract section 3, `days`).
pub const DAYS: usize = 14;

/// `rainy` from this rain probability up: the 60% of the `rain-outdoor` rule (agent.md 4.5).
pub const RAINY_FROM_PERCENT: u8 = 60;

/// Where "now" comes from; tests pass a fixed or moving one.
pub type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

/// The real clock.
pub fn system_clock() -> Clock {
    Arc::new(Utc::now)
}

/// A good answer is served this long before the source is asked again (contract section 1).
pub const FRESH_FOR: TimeDelta = TimeDelta::hours(1);

/// Asia/Ho_Chi_Minh has no daylight saving time: always UTC+07:00.
const SAIGON_OFFSET_SECS: i32 = 7 * 3600;

/// Said of a code the table below does not know (contract section 3, `summary`).
pub const UNKNOWN_SUMMARY: &str = "Không rõ";

/// WMO weather codes as Open-Meteo documents them, described in Vietnamese.
pub const WMO_CODES: [(i64, &str); 28] = [
    (0, "Trời quang"),
    (1, "Gần như quang đãng"),
    (2, "Có mây"),
    (3, "Nhiều mây"),
    (45, "Sương mù"),
    (48, "Sương mù đóng băng"),
    (51, "Mưa phùn nhẹ"),
    (53, "Mưa phùn"),
    (55, "Mưa phùn dày"),
    (56, "Mưa phùn lạnh nhẹ"),
    (57, "Mưa phùn lạnh dày"),
    (61, "Mưa nhẹ"),
    (63, "Mưa vừa"),
    (65, "Mưa to"),
    (66, "Mưa lạnh nhẹ"),
    (67, "Mưa lạnh to"),
    (71, "Tuyết rơi nhẹ"),
    (73, "Tuyết rơi vừa"),
    (75, "Tuyết rơi dày"),
    (77, "Hạt tuyết"),
    (80, "Mưa rào nhẹ"),
    (81, "Mưa rào"),
    (82, "Mưa rào rất to"),
    (85, "Mưa tuyết nhẹ"),
    (86, "Mưa tuyết dày"),
    (95, "Dông"),
    (96, "Dông kèm mưa đá nhẹ"),
    (99, "Dông kèm mưa đá to"),
];

pub fn summary_of(code: i64) -> &'static str {
    WMO_CODES
        .iter()
        .find(|(c, _)| *c == code)
        .map_or(UNKNOWN_SUMMARY, |(_, s)| s)
}

/// Today's date in Asia/Ho_Chi_Minh (contract section 1, `day`).
pub fn saigon_today(now: DateTime<Utc>) -> NaiveDate {
    let offset = FixedOffset::east_opt(SAIGON_OFFSET_SECS).expect("+07:00 is within a day");
    now.with_timezone(&offset).date_naive()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocationView {
    pub name: &'static str,
    pub lat: f64,
    pub lon: f64,
    pub timezone: &'static str,
}

/// The fixed location of contract section 3: the centre of HCMC.
pub const LOCATION: LocationView = LocationView {
    name: "TP. Hồ Chí Minh",
    lat: 10.7769,
    lon: 106.7009,
    timezone: "Asia/Ho_Chi_Minh",
};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HolidayView {
    pub name: String,
    pub name_en: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayView {
    pub day: String,
    pub weather_code: i64,
    pub summary: &'static str,
    pub rain_probability_max: u8,
    pub precipitation_mm: f64,
    pub temp_max_c: Option<f64>,
    pub temp_min_c: Option<f64>,
    pub rainy: bool,
    pub holiday: Option<HolidayView>,
}

/// The Weather resource of contract section 3.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WeatherView {
    pub location: LocationView,
    pub holidays_available: bool,
    pub days: Vec<DayView>,
}

/// Why there is no forecast to give. Logged; the client sees `503 weather-unavailable`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WeatherError {
    Unavailable(String),
}

impl std::fmt::Display for WeatherError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(why) => write!(f, "weather unavailable: {why}"),
        }
    }
}

fn malformed(why: &str) -> WeatherError {
    WeatherError::Unavailable(format!("malformed forecast: {why}"))
}

/// A whole percentage 0..=100 from a JSON number; `null` or absent is 0 (contract section 3).
fn percent(v: Option<&Value>) -> Result<u8, WeatherError> {
    let Some(v) = v.filter(|v| !v.is_null()) else {
        return Ok(0);
    };
    if let Some(n) = v.as_u64() {
        return u8::try_from(n.min(100)).map_err(|_| malformed("rain probability"));
    }
    let x = v
        .as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| malformed("rain probability is not a number"))?;
    let x = x.round().clamp(0.0, 100.0);
    (0..=100u8)
        .find(|p| f64::from(*p) >= x)
        .ok_or_else(|| malformed("rain probability"))
}

/// A measure that may be `null` in the source; anything else that is not a number is malformed.
fn measure(v: Option<&Value>) -> Result<Option<f64>, WeatherError> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|x| x.is_finite())
            .map(Some)
            .ok_or_else(|| malformed("a measure is not a number")),
    }
}

/// One forecast day, its date kept next to the view so slicing needs no reparsing.
#[derive(Debug, Clone, PartialEq)]
pub struct ForecastDay {
    pub date: NaiveDate,
    pub view: DayView,
    /// Rain probability of each hour 00..23, when the source sent a complete hourly series
    /// for this day. Not part of `GET /weather`: the agent's rain rule reads it
    /// (docs/contract/agent.md section 4.5 `rain-outdoor`).
    pub rain_by_hour: Option<[u8; 24]>,
}

/// Open-Meteo's optional `hourly.precipitation_probability`, by day. A day is kept only with
/// all 24 hours as whole percents; anything else is left out, and the daily maximum stands in.
fn hourly_rain(root: &Value) -> HashMap<NaiveDate, [u8; 24]> {
    let mut filled: HashMap<NaiveDate, ([u8; 24], u32)> = HashMap::new();
    let series = |name: &str| {
        root.get("hourly")
            .and_then(|h| h.get(name))
            .and_then(Value::as_array)
    };
    let (Some(time), Some(rain)) = (series("time"), series("precipitation_probability")) else {
        return HashMap::new();
    };
    for (t, p) in time.iter().zip(rain) {
        // "2026-12-10T13:00"
        let Some((day, clock)) = t.as_str().and_then(|s| s.split_once('T')) else {
            continue;
        };
        let (Ok(date), Some(hour), Ok(percent)) = (
            NaiveDate::parse_from_str(day, "%Y-%m-%d"),
            clock.get(..2).and_then(|h| h.parse::<usize>().ok()),
            percent(Some(p)),
        ) else {
            continue;
        };
        let entry = filled.entry(date).or_insert(([0; 24], 0));
        if let Some(slot) = entry.0.get_mut(hour) {
            *slot = percent;
            entry.1 |= 1 << hour;
        }
    }
    filled
        .into_iter()
        .filter(|(_, (_, seen))| *seen == (1 << 24) - 1)
        .map(|(date, (hours, _))| (date, hours))
        .collect()
}

/// Maps every day of Open-Meteo's daily forecast. Bad JSON, a missing series or days that are
/// not consecutive is `Unavailable` (contract section 2); whether 14 of them start today is
/// `slice`'s question.
pub fn parse_forecast(body: &[u8]) -> Result<Vec<ForecastDay>, WeatherError> {
    let root: Value = serde_json::from_slice(body).map_err(|_| malformed("not JSON"))?;
    let daily = root.get("daily").ok_or_else(|| malformed("no `daily`"))?;
    let series = |name: &str| -> Result<&Vec<Value>, WeatherError> {
        daily
            .get(name)
            .and_then(Value::as_array)
            .ok_or_else(|| malformed(&format!("no `daily.{name}`")))
    };
    let time = series("time")?;
    let codes = series("weather_code")?;
    let probability = series("precipitation_probability_max")?;
    let precipitation = series("precipitation_sum")?;
    let temp_max = series("temperature_2m_max")?;
    let temp_min = series("temperature_2m_min")?;

    let hourly = hourly_rain(&root);

    let mut days: Vec<ForecastDay> = Vec::with_capacity(time.len());
    for (i, t) in time.iter().enumerate() {
        let date = t
            .as_str()
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
            .ok_or_else(|| malformed("a day is not YYYY-MM-DD"))?;
        if let Some(prev) = days.last()
            && prev.date.succ_opt() != Some(date)
        {
            return Err(malformed("the days are not consecutive"));
        }
        // Open-Meteo sends `null` for the last days of a 16-day request until the model run
        // covers them: keep the complete days before the first gap. Whether 14 from today are
        // left is `slice`'s question (contract section 1), so a short forecast is still a 503.
        let Some(weather_code) = codes.get(i).and_then(Value::as_i64) else {
            break;
        };
        let rain_probability_max = percent(probability.get(i))?;
        let precipitation_mm = measure(precipitation.get(i))?.unwrap_or(0.0).max(0.0);
        days.push(ForecastDay {
            date,
            view: DayView {
                day: date.format("%Y-%m-%d").to_string(),
                weather_code,
                summary: summary_of(weather_code),
                rain_probability_max,
                precipitation_mm,
                temp_max_c: measure(temp_max.get(i))?,
                temp_min_c: measure(temp_min.get(i))?,
                rainy: rain_probability_max >= RAINY_FROM_PERCENT,
                holiday: None,
            },
            rain_by_hour: hourly.get(&date).copied(),
        });
    }
    Ok(days)
}

/// The 14 days from `today`, or `None` when the forecast does not cover them (contract
/// section 1). `days` are consecutive, as `parse_forecast` checked.
pub fn slice(days: &[ForecastDay], today: NaiveDate) -> Option<&[ForecastDay]> {
    let start = days.iter().position(|d| d.date == today)?;
    days.get(start..start.checked_add(DAYS)?)
}

/// Nager.Date's holidays by day. Only national ones (`global` true or absent); the first of
/// several on one day wins (contract section 3, `holiday`). An entry without a date or a name
/// is skipped; only a body that is not a JSON list voids the year.
pub fn parse_holidays(body: &[u8]) -> Result<HashMap<NaiveDate, HolidayView>, String> {
    let root: Value = serde_json::from_slice(body).map_err(|_| "holidays are not JSON")?;
    let list = root.as_array().ok_or("holidays are not a list")?;
    let mut out = HashMap::new();
    for h in list {
        if h.get("global").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let date = h
            .get("date")
            .and_then(Value::as_str)
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
        let name = h.get("localName").and_then(Value::as_str);
        let name_en = h.get("name").and_then(Value::as_str);
        let (Some(date), Some(name), Some(name_en)) = (date, name, name_en) else {
            tracing::warn!("skipping a holiday without a date or a name");
            continue;
        };
        out.entry(date).or_insert_with(|| HolidayView {
            name: name.to_string(),
            name_en: name_en.to_string(),
        });
    }
    Ok(out)
}

/// Holidays by year, as last fetched.
type Holidays = HashMap<i32, HashMap<NaiveDate, HolidayView>>;

/// The years `days` span: one, or two across New Year.
fn years_of(days: &[ForecastDay]) -> Vec<i32> {
    let mut years: Vec<i32> = days.iter().map(|d| d.date.year()).collect();
    years.dedup();
    years
}

/// The answer for 14 covered days. `holidaysAvailable` is true when every year they span has
/// holidays from some fetch, the last good one when the latest failed (contract section 4.1).
fn build_view(days: &[ForecastDay], holidays: &Holidays) -> WeatherView {
    let holidays_available = years_of(days).iter().all(|y| holidays.contains_key(y));
    let days = days
        .iter()
        .map(|d| DayView {
            holiday: if holidays_available {
                holidays
                    .get(&d.date.year())
                    .and_then(|h| h.get(&d.date))
                    .cloned()
            } else {
                None
            },
            ..d.view.clone()
        })
        .collect();
    WeatherView {
        location: LOCATION,
        holidays_available,
        days,
    }
}

/// One day as the agent reads it: the day of `GET /weather` plus the rain of each hour.
#[derive(Debug, Clone, PartialEq)]
pub struct DayOutlook {
    pub date: NaiveDate,
    /// 0 for today (Asia/Ho_Chi_Minh), 1 for tomorrow, ...
    pub days_ahead: usize,
    pub view: DayView,
    /// Rain probability of each hour 00..23; the day's maximum in every hour when the source
    /// has no hourly numbers for the day.
    pub rain_by_hour: [u8; 24],
}

struct Forecast {
    at: DateTime<Utc>,
    days: Vec<ForecastDay>,
}

#[derive(Default)]
struct Slot {
    forecast: Option<Forecast>,
    holidays: Holidays,
}

/// The last good forecast and holidays in front of a source.
///
/// `slot` is locked only to read or write, never across an upstream call, so requests served
/// from the cache never wait. `refresh` lets one request at a time ask the source; the others
/// wait for it and then find the fresh copy.
pub struct CachedWeather {
    source: Arc<dyn WeatherSource>,
    clock: Clock,
    slot: Mutex<Slot>,
    refresh: tokio::sync::Mutex<()>,
    /// `holiday_on` asks the source for one year at a time.
    holiday_fetch: tokio::sync::Mutex<()>,
    /// When fetching a year's holidays for `holiday_on` last failed: not asked again for
    /// `FRESH_FOR`, so a down Nager.Date does not slow every itinerary read.
    holiday_failures: Mutex<HashMap<i32, DateTime<Utc>>>,
}

impl CachedWeather {
    pub fn new(source: Arc<dyn WeatherSource>, clock: Clock) -> Self {
        Self {
            source,
            clock,
            slot: Mutex::new(Slot::default()),
            refresh: tokio::sync::Mutex::new(()),
            holiday_fetch: tokio::sync::Mutex::new(()),
            holiday_failures: Mutex::new(HashMap::new()),
        }
    }

    /// The holiday on `day` when its year's list is cached: `Some(None)` for a day that is not
    /// one, `None` when the year is not known yet.
    fn known_holiday(&self, day: NaiveDate) -> Option<Option<HolidayView>> {
        let slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        slot.holidays
            .get(&day.year())
            .map(|year| year.get(&day).cloned())
    }

    /// The national public holiday on `day`, for any day of any year (docs/contract/agent.md
    /// 4.5 "Ngày lễ"), not only the forecast's. The year's list comes from the cache `refresh`
    /// fills, or is fetched here once and kept. `None` when `day` is no holiday or the list
    /// cannot be had.
    pub async fn holiday_on(&self, day: NaiveDate) -> Option<HolidayView> {
        if let Some(known) = self.known_holiday(day) {
            return known;
        }
        let _one_at_a_time = self.holiday_fetch.lock().await;
        if let Some(known) = self.known_holiday(day) {
            return known;
        }
        let year = day.year();
        let now = (self.clock)();
        let failed_lately = self
            .holiday_failures
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&year)
            .is_some_and(|at| now.signed_duration_since(*at) < FRESH_FOR);
        if failed_lately {
            return None;
        }
        let parsed = match timeout(UPSTREAM_TIMEOUT, self.source.holidays(year)).await {
            Ok(Ok(body)) => parse_holidays(&body),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err("the holidays timed out".to_string()),
        };
        match parsed {
            Ok(list) => {
                let found = list.get(&day).cloned();
                self.slot
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .holidays
                    .insert(year, list);
                found
            }
            Err(why) => {
                tracing::warn!(year, error = %why, "holidays unavailable");
                self.holiday_failures
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(year, now);
                None
            }
        }
    }

    /// The 14 days from `today` out of the stored copy, if it is `fresh` enough and covers them.
    fn stored(&self, today: NaiveDate, fresh: impl Fn(&Forecast) -> bool) -> Option<WeatherView> {
        let slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let forecast = slot.forecast.as_ref().filter(|f| fresh(f))?;
        let days = slice(&forecast.days, today)?;
        Some(build_view(days, &slot.holidays))
    }

    /// Contract section 4.1, steps 1 and 2.
    pub async fn get(&self) -> Result<WeatherView, WeatherError> {
        let now = (self.clock)();
        let today = saigon_today(now);
        let young = |f: &Forecast| now.signed_duration_since(f.at) < FRESH_FOR;

        // 1. A copy younger than an hour that covers the 14 days from today.
        if let Some(view) = self.stored(today, young) {
            return Ok(view);
        }
        let _single_flight = self.refresh.lock().await;
        if let Some(view) = self.stored(today, young) {
            return Ok(view);
        }
        match self.refresh(now, today).await {
            Ok(()) => self
                .stored(today, |_| true)
                .ok_or_else(|| malformed("the new forecast does not cover today")),
            // 2. The source failed: an older copy only while it still covers the 14 days.
            Err(e) => match self.stored(today, |_| true) {
                Some(view) => {
                    tracing::warn!(error = %e, "serving the last good forecast");
                    Ok(view)
                }
                None => Err(e),
            },
        }
    }

    /// The 14 days of `get`, each with its hourly rain, for the agent's `get_weather` tool and
    /// rain rule. Empty when there is no forecast to serve: the agent then works without one.
    pub async fn outlook(&self) -> Vec<DayOutlook> {
        let Ok(view) = self.get().await else {
            return Vec::new();
        };
        let slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let hourly = |day: &str| {
            slot.forecast
                .as_ref()
                .and_then(|f| f.days.iter().find(|d| d.view.day == day))
                .and_then(|d| d.rain_by_hour)
        };
        view.days
            .into_iter()
            .enumerate()
            .filter_map(|(days_ahead, view)| {
                let date = NaiveDate::parse_from_str(&view.day, "%Y-%m-%d").ok()?;
                let rain_by_hour = hourly(&view.day).unwrap_or([view.rain_probability_max; 24]);
                Some(DayOutlook {
                    date,
                    days_ahead,
                    view,
                    rain_by_hour,
                })
            })
            .collect()
    }

    /// Asks the source for the forecast, then for the holidays of its years at once. Each
    /// phase is cut at `UPSTREAM_TIMEOUT`, so a whole refresh takes at most twice that. A
    /// holiday failure keeps that year's last good holidays.
    async fn refresh(&self, now: DateTime<Utc>, today: NaiveDate) -> Result<(), WeatherError> {
        let body = timeout(UPSTREAM_TIMEOUT, self.source.forecast())
            .await
            .map_err(|_| WeatherError::Unavailable("the forecast timed out".into()))?
            .map_err(|e| WeatherError::Unavailable(e.to_string()))?;
        let days = parse_forecast(&body)?;
        if slice(&days, today).is_none() {
            return Err(malformed("fewer than 14 days from today"));
        }

        let years = years_of(&days);
        let fetch_year = |year: i32| async move {
            let parsed = match self.source.holidays(year).await {
                Ok(body) => parse_holidays(&body),
                Err(e) => Err(e.to_string()),
            };
            (year, parsed)
        };
        // Sixteen days span one year, or two across New Year.
        let both = async {
            match years.as_slice() {
                [a, b, ..] => {
                    let (a, b) = tokio::join!(fetch_year(*a), fetch_year(*b));
                    vec![a, b]
                }
                [a] => vec![fetch_year(*a).await],
                [] => Vec::new(),
            }
        };
        let fetched = timeout(UPSTREAM_TIMEOUT, both).await.unwrap_or_else(|_| {
            years
                .iter()
                .map(|y| (*y, Err("the holidays timed out".to_string())))
                .collect()
        });

        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        for (year, parsed) in fetched {
            match parsed {
                Ok(h) => {
                    slot.holidays.insert(year, h);
                }
                Err(why) => tracing::warn!(year, error = %why, "holidays unavailable"),
            }
        }
        slot.forecast = Some(Forecast { at: now, days });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        source::{FixedWeatherSource, SourceError},
        *,
    };
    use chrono::TimeZone;
    use serde_json::json;

    fn forecast_from(first: NaiveDate, days: usize, probability: u64) -> Vec<u8> {
        let time: Vec<String> = first
            .iter_days()
            .take(days)
            .map(|d| d.format("%Y-%m-%d").to_string())
            .collect();
        json!({
            "daily": {
                "time": time,
                "weather_code": vec![61; days],
                "precipitation_probability_max": vec![probability; days],
                "precipitation_sum": vec![4.2; days],
                "temperature_2m_max": vec![31.5; days],
                "temperature_2m_min": vec![24.1; days],
            }
        })
        .to_string()
        .into_bytes()
    }

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, min, 0)
            .single()
            .expect("a valid test time")
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("a valid test date")
    }

    /// A clock the test moves.
    fn clock(start: DateTime<Utc>) -> (Clock, Arc<Mutex<DateTime<Utc>>>) {
        let now = Arc::new(Mutex::new(start));
        let read = now.clone();
        (
            Arc::new(move || *read.lock().unwrap_or_else(|e| e.into_inner())),
            now,
        )
    }

    fn set(now: &Mutex<DateTime<Utc>>, to: DateTime<Utc>) {
        *now.lock().unwrap_or_else(|e| e.into_inner()) = to;
    }

    #[test]
    fn every_wmo_code_has_a_vietnamese_summary() {
        for (code, summary) in WMO_CODES {
            assert_eq!(summary_of(code), summary);
            assert_ne!(summary, UNKNOWN_SUMMARY, "code {code}");
            assert!(!summary.is_empty());
        }
        assert_eq!(summary_of(61), "Mưa nhẹ");
        assert_eq!(summary_of(2), "Có mây");
        assert_eq!(summary_of(42), UNKNOWN_SUMMARY);
    }

    #[test]
    fn today_is_saigon_time_at_23_30_utc() {
        assert_eq!(saigon_today(at(2026, 12, 30, 23, 30)), date(2026, 12, 31));
        assert_eq!(saigon_today(at(2026, 12, 30, 16, 59)), date(2026, 12, 30));
        assert_eq!(saigon_today(at(2026, 12, 30, 17, 0)), date(2026, 12, 31));
    }

    /// Open-Meteo leaves the last day of a 16-day request `null` until the model covers it
    /// (seen live on 2026-12-09): the 15 complete days still give 14 from today.
    #[test]
    fn trailing_days_without_data_are_dropped_not_fatal() {
        let today = date(2026, 12, 9);
        let mut body: Value =
            serde_json::from_slice(&forecast_from(today, 16, 0)).expect("sample JSON");
        for series in ["weather_code", "precipitation_sum", "temperature_2m_max"] {
            body["daily"][series][15] = Value::Null;
        }
        let days = parse_forecast(body.to_string().as_bytes()).expect("15 complete days");
        assert_eq!(days.len(), 15);
        assert_eq!(slice(&days, today).map(<[_]>::len), Some(DAYS));
        assert_eq!(slice(&days, date(2026, 12, 11)), None);
    }

    #[test]
    fn slice_needs_14_days_from_today() {
        let today = date(2026, 12, 9);
        let days = parse_forecast(&forecast_from(today, 16, 0)).expect("16 days");
        assert_eq!(slice(&days, today).map(<[_]>::len), Some(DAYS));
        let two_on = date(2026, 12, 11);
        assert_eq!(
            slice(&days, two_on).and_then(|d| d.first()).map(|d| d.date),
            Some(two_on)
        );
        assert!(slice(&days, date(2026, 12, 12)).is_none(), "13 days left");
        assert!(slice(&days, date(2026, 12, 8)).is_none(), "yesterday");
        assert!(parse_forecast(b"{not json").is_err());
    }

    #[test]
    fn a_fractional_probability_is_rounded_into_0_to_100() {
        assert_eq!(percent(Some(&json!(59.6))), Ok(60));
        assert_eq!(percent(Some(&json!(140))), Ok(100));
        assert_eq!(percent(Some(&json!(-3.0))), Ok(0));
        assert_eq!(percent(Some(&Value::Null)), Ok(0));
        assert!(percent(Some(&json!("70"))).is_err());
    }

    #[test]
    fn a_malformed_holiday_entry_is_skipped_not_the_year() {
        let body = json!([
            { "date": "2027-01-01", "localName": "Tết Dương lịch", "name": "New Year's Day" },
            { "date": "not a date", "localName": "x", "name": "x" },
            { "date": "2027-04-30" }
        ])
        .to_string()
        .into_bytes();
        let parsed = parse_holidays(&body).expect("a list");
        assert_eq!(parsed.len(), 1);
        assert!(parse_holidays(b"{}").is_err());
    }

    #[tokio::test]
    async fn the_days_crossing_new_year_get_both_years_holidays() {
        let (clock, _) = clock(at(2026, 12, 30, 23, 30));
        let new_year = json!([
            { "date": "2027-01-01", "localName": "Tết Dương lịch", "name": "New Year's Day", "global": true }
        ])
        .to_string()
        .into_bytes();
        let source = FixedWeatherSource::new(Ok(forecast_from(date(2026, 12, 31), 16, 70)))
            .with_holidays(2026, Ok(b"[]".to_vec()))
            .with_holidays(2027, Ok(new_year));
        let cache = CachedWeather::new(Arc::new(source), clock);
        let view = cache.get().await.expect("a view");
        assert!(view.holidays_available);
        assert_eq!(
            view.days.first().map(|d| d.day.as_str()),
            Some("2026-12-31")
        );
        assert_eq!(
            view.days.get(1).and_then(|d| d.holiday.clone()),
            Some(HolidayView {
                name: "Tết Dương lịch".into(),
                name_en: "New Year's Day".into()
            })
        );
    }

    #[tokio::test]
    async fn without_the_second_years_holidays_none_are_available() {
        let (clock, _) = clock(at(2026, 12, 30, 23, 30));
        let source = FixedWeatherSource::new(Ok(forecast_from(date(2026, 12, 31), 16, 70)))
            .with_holidays(2026, Ok(b"[]".to_vec()));
        let cache = CachedWeather::new(Arc::new(source), clock);
        let view = cache.get().await.expect("a view");
        assert!(!view.holidays_available);
        assert!(view.days.iter().all(|d| d.holiday.is_none()));
    }

    #[tokio::test]
    async fn the_cache_asks_again_only_after_an_hour() {
        let start = at(2026, 12, 9, 2, 0);
        let (clock, now) = clock(start);
        let source = Arc::new(
            FixedWeatherSource::new(Ok(forecast_from(saigon_today(start), 16, 10)))
                .with_holidays(2026, Ok(b"[]".to_vec())),
        );
        let cache = CachedWeather::new(source.clone(), clock);
        assert!(cache.get().await.is_ok());
        set(&now, start + TimeDelta::minutes(59));
        assert!(cache.get().await.is_ok());
        assert_eq!(source.forecast_calls(), 1);

        source.set_forecast(Ok(forecast_from(saigon_today(start), 16, 90)));
        set(&now, start + TimeDelta::hours(1));
        let fresh = cache.get().await.expect("a fresh answer");
        assert_eq!(source.forecast_calls(), 2);
        assert!(fresh.days.iter().all(|d| d.rainy));
    }

    #[tokio::test]
    async fn a_failing_source_falls_back_only_while_the_copy_covers_14_days() {
        let start = at(2026, 12, 9, 2, 0);
        let (clock, now) = clock(start);
        let source = Arc::new(
            FixedWeatherSource::new(Ok(forecast_from(saigon_today(start), 16, 10)))
                .with_holidays(2026, Ok(b"[]".to_vec())),
        );
        let cache = CachedWeather::new(source.clone(), clock);
        assert!(cache.get().await.is_ok());

        source.set_forecast(Err(SourceError("down".into())));
        set(&now, start + TimeDelta::days(2));
        let old = cache.get().await.expect("the old copy still covers");
        assert_eq!(old.days.first().map(|d| d.day.as_str()), Some("2026-12-11"));
        set(&now, start + TimeDelta::days(3));
        assert!(matches!(
            cache.get().await,
            Err(WeatherError::Unavailable(_))
        ));
    }

    #[tokio::test]
    async fn no_good_answer_yet_and_the_source_fails_is_unavailable() {
        let (clock, _) = clock(at(2026, 12, 9, 2, 0));
        let source = FixedWeatherSource::new(Ok(b"{\"daily\":{}}".to_vec()));
        let cache = CachedWeather::new(Arc::new(source), clock);
        assert!(matches!(
            cache.get().await,
            Err(WeatherError::Unavailable(_))
        ));
    }

    /// `forecast_from` plus an hourly series: `wet` percent at 14:00 of every day, 5 elsewhere.
    fn forecast_with_hours(first: NaiveDate, days: usize, wet: u64) -> Vec<u8> {
        let mut root: Value = serde_json::from_slice(&forecast_from(first, days, 70)).unwrap();
        let mut time = Vec::new();
        let mut rain = Vec::new();
        for d in first.iter_days().take(days) {
            for h in 0..24 {
                time.push(format!("{}T{h:02}:00", d.format("%Y-%m-%d")));
                rain.push(if h == 14 { wet } else { 5 });
            }
        }
        root["hourly"] = json!({ "time": time, "precipitation_probability": rain });
        root.to_string().into_bytes()
    }

    #[test]
    fn hourly_rain_is_kept_per_day_when_the_source_sends_it() {
        let days = parse_forecast(&forecast_with_hours(date(2026, 12, 10), 16, 85)).unwrap();
        let hours = days[0].rain_by_hour.expect("a complete day");
        assert_eq!(hours[14], 85);
        assert_eq!(hours[13], 5);
        // The daily view is what it was without the hourly series.
        assert_eq!(days[0].view.rain_probability_max, 70);
    }

    #[test]
    fn a_forecast_without_hours_or_with_a_short_day_has_no_hourly_rain() {
        let days = parse_forecast(&forecast_from(date(2026, 12, 10), 16, 70)).unwrap();
        assert_eq!(days[0].rain_by_hour, None);

        let mut root: Value =
            serde_json::from_slice(&forecast_with_hours(date(2026, 12, 10), 16, 85)).unwrap();
        // Drop the first hour of the first day: that day is incomplete, the next is whole.
        root["hourly"]["time"].as_array_mut().unwrap().remove(0);
        root["hourly"]["precipitation_probability"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        let days = parse_forecast(root.to_string().as_bytes()).unwrap();
        assert_eq!(days[0].rain_by_hour, None);
        assert!(days[1].rain_by_hour.is_some());
    }

    #[tokio::test]
    async fn the_outlook_has_hourly_rain_or_the_daily_maximum_in_every_hour() {
        let now = at(2026, 12, 10, 3, 0);
        let clock: Clock = Arc::new(move || now);
        let hourly = CachedWeather::new(
            Arc::new(FixedWeatherSource::new(Ok(forecast_with_hours(
                date(2026, 12, 10),
                16,
                85,
            )))),
            clock.clone(),
        );
        let days = hourly.outlook().await;
        assert_eq!(days.len(), DAYS);
        assert_eq!((days[0].days_ahead, days[0].date), (0, date(2026, 12, 10)));
        assert_eq!(days[3].days_ahead, 3);
        assert_eq!((days[0].rain_by_hour[14], days[0].rain_by_hour[9]), (85, 5));

        let daily = CachedWeather::new(
            Arc::new(FixedWeatherSource::new(Ok(forecast_from(
                date(2026, 12, 10),
                16,
                70,
            )))),
            clock.clone(),
        );
        assert_eq!(daily.outlook().await[0].rain_by_hour, [70; 24]);

        let down = CachedWeather::new(
            Arc::new(FixedWeatherSource::new(Err(SourceError("down".into())))),
            clock,
        );
        assert!(down.outlook().await.is_empty());
    }
}
