//! Contract tests for `GET /weather`, following docs/contract/weather.md.
//! Section numbers in the test names point at that file. The source is a
//! `FixedWeatherSource` returning raw Open-Meteo and Nager.Date bodies: no network.

use std::sync::{Arc, Mutex, OnceLock};

use atp_api::{
    AppState, build_app,
    config::Config,
    db::Db,
    problem::{ProblemType, TYPE_BASE},
    weather::{
        Clock,
        source::{FixedWeatherSource, SourceError},
    },
};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Request, StatusCode},
};
use chrono::{DateTime, Days, NaiveDate, TimeDelta, TimeZone, Utc};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

// ---------- fixture ----------

/// 23:40 on 30 December in Saigon (16:40 UTC): 20 minutes before a day, and two days before a
/// year, change.
fn start() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 30, 16, 40, 0).unwrap()
}

/// Today in Saigon at `start()`.
fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 30).unwrap()
}

fn day(offset: u64) -> NaiveDate {
    today().checked_add_days(Days::new(offset)).unwrap()
}

fn ymd(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// Open-Meteo's daily answer: 16 days from `first`, the first 14 with the rain probabilities
/// given.
fn forecast_from(first: NaiveDate, probabilities: [Value; 14]) -> Vec<u8> {
    let time: Vec<String> = first.iter_days().take(16).map(ymd).collect();
    let mut probabilities = probabilities.to_vec();
    probabilities.extend([json!(30), json!(30)]);
    json!({
        "latitude": 10.75,
        "longitude": 106.75,
        "timezone": "Asia/Ho_Chi_Minh",
        "daily_units": { "time": "iso8601", "precipitation_sum": "mm" },
        "daily": {
            "time": time,
            "weather_code": [61, 2, 3, 80, 95, 0, 1, 45, 63, 65, 81, 82, 51, 199, 3, 3],
            "precipitation_probability_max": probabilities,
            "precipitation_sum": [4.2, 0.0, null, 1.5, 12.3, 0.0, 0.0, 0.0, 3.0, 20.1, 5.5, 30.0, 0.4, 0.0, 0.0, 0.0],
            "temperature_2m_max": [31.5, 32.0, 33.1, 30.2, 29.9, 33.0, 32.8, 31.0, 30.0, 29.0, 30.5, 28.7, 31.2, null, 31.0, 31.0],
            "temperature_2m_min": [24.1, 23.8, 24.0, 24.5, 23.9, 24.2, 24.0, 23.5, 24.4, 24.0, 23.7, 23.6, 24.1, null, 24.0, 24.0]
        }
    })
    .to_string()
    .into_bytes()
}

fn probabilities() -> [Value; 14] {
    [
        json!(70),
        json!(10),
        json!(59),
        json!(60),
        json!(100),
        json!(0),
        json!(null),
        json!(5),
        json!(61),
        json!(80),
        json!(45),
        json!(90),
        json!(20),
        json!(0),
    ]
}

fn forecast() -> Vec<u8> {
    forecast_from(today(), probabilities())
}

/// Nager.Date's 2027: New Year (day 2 from `today()`) twice, the first wins, and a regional
/// holiday on day 3.
fn holidays_2027() -> Vec<u8> {
    json!([
        {
            "date": "2027-01-01", "localName": "Tết Dương lịch", "name": "New Year's Day",
            "countryCode": "VN", "fixed": true, "global": true, "counties": null,
            "launchYear": null, "types": ["Public"]
        },
        {
            "date": "2027-01-01", "localName": "Ngày thứ hai", "name": "Second one",
            "countryCode": "VN", "global": true, "types": ["Public"]
        },
        {
            "date": "2027-01-02", "localName": "Lễ địa phương", "name": "Regional",
            "countryCode": "VN", "global": false, "types": ["Public"]
        }
    ])
    .to_string()
    .into_bytes()
}

fn holidays_2026() -> Vec<u8> {
    json!([
        { "date": "2026-09-02", "localName": "Quốc khánh", "name": "National Day", "global": true }
    ])
    .to_string()
    .into_bytes()
}

fn source() -> FixedWeatherSource {
    FixedWeatherSource::new(Ok(forecast()))
        .with_holidays(2026, Ok(holidays_2026()))
        .with_holidays(2027, Ok(holidays_2027()))
}

/// A clock the test moves, starting at `start()`.
struct TestClock(Arc<Mutex<DateTime<Utc>>>);

impl TestClock {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(start())))
    }
    fn clock(&self) -> Clock {
        let now = self.0.clone();
        Arc::new(move || *now.lock().unwrap())
    }
    fn advance(&self, by: TimeDelta) {
        let mut now = self.0.lock().unwrap();
        *now += by;
    }
}

fn app_at(source: Arc<FixedWeatherSource>, clock: &TestClock) -> Router {
    let config = Config {
        port: 0,
        web_origins: vec!["http://localhost:3000".into()],
        database_url: None,
    };
    build_app(
        &config,
        AppState::new(Db::disabled()).with_weather(source, clock.clock()),
    )
}

fn app_with(source: FixedWeatherSource) -> Router {
    app_at(Arc::new(source), &TestClock::new())
}

fn app() -> Router {
    app_with(source())
}

fn first_day(res: &Res) -> &str {
    res.json["days"][0]["day"].as_str().unwrap_or_default()
}

struct Res {
    status: StatusCode,
    headers: HeaderMap,
    json: Value,
}

async fn send(app: &Router, method: &str) -> Res {
    let req = Request::builder()
        .method(method)
        .uri("/weather")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Res {
        status: parts.status,
        headers: parts.headers,
        json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

/// One row of the problem table in section 2 of the contract.
#[derive(Debug, Clone)]
struct Row {
    slug: String,
    status: u16,
    title: String,
}

/// The problem table of section 2, read from the contract file itself.
fn contract_table() -> &'static Vec<Row> {
    static TABLE: OnceLock<Vec<Row>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/contract/weather.md"
        );
        let doc = std::fs::read_to_string(path).expect("docs/contract/weather.md exists");
        doc.lines()
            .filter_map(|line| {
                let cells: Vec<&str> = line.split('|').map(str::trim).collect();
                // | `slug` | 503 | Title | When |
                let slug = cells.get(1)?.strip_prefix('`')?.strip_suffix('`')?;
                let status: u16 = cells.get(2)?.parse().ok()?;
                Some(Row {
                    slug: slug.to_string(),
                    status,
                    title: cells.get(3)?.to_string(),
                })
            })
            .collect()
    })
}

/// Section 2: every problem has the same shape, `status`/`title` are the ones the
/// **contract** names for that slug, and there are no extra members.
fn assert_problem(res: &Res, kind: ProblemType) {
    let slug = kind.slug();
    let row = contract_table()
        .iter()
        .find(|r| r.slug == slug)
        .unwrap_or_else(|| panic!("`{slug}` is not in the contract's problem table"));
    assert_eq!(
        res.status.as_u16(),
        row.status,
        "status for {slug}: {}",
        res.json
    );
    assert_eq!(
        res.headers["content-type"], "application/problem+json",
        "content-type for {slug}"
    );
    assert_eq!(res.json["type"], format!("{TYPE_BASE}{slug}"));
    assert_eq!(res.json["title"], row.title.as_str());
    assert_eq!(res.json["status"], row.status);
    let detail = res.json["detail"].as_str().expect("detail is a string");
    assert!(!detail.is_empty());
    assert!(!detail.contains("http"), "detail must not carry a URL");
    let allowed = ["type", "title", "status", "detail"];
    for k in res.json.as_object().unwrap().keys() {
        assert!(allowed.contains(&k.as_str()), "{slug} must not carry `{k}`");
    }
}

// ---------- section 2: the problem table is the code ----------

#[test]
fn s2_problem_table_matches_the_code() {
    let mut in_doc: Vec<(String, u16, String)> = contract_table()
        .iter()
        .map(|r| (r.slug.clone(), r.status, r.title.clone()))
        .collect();
    let mut in_code: Vec<(String, u16, String)> = ProblemType::WEATHER
        .iter()
        .map(|k| (k.slug().into(), k.status().as_u16(), k.title().into()))
        .collect();
    in_doc.sort();
    in_code.sort();
    assert_eq!(
        in_doc, in_code,
        "section 2 of the contract and problem.rs disagree"
    );
}

#[tokio::test]
async fn s2_405_with_allow_header_for_other_methods() {
    for method in ["POST", "PUT", "DELETE", "PATCH"] {
        let res = send(&app(), method).await;
        assert_problem(&res, ProblemType::MethodNotAllowed);
        assert_eq!(res.headers["allow"], "GET, HEAD", "{method}");
    }
}

#[tokio::test]
async fn s2_503_weather_unavailable_when_source_fails_and_no_cache() {
    let source = FixedWeatherSource::new(Err(SourceError("timed out after 5 s".into())))
        .with_holidays(2026, Ok(holidays_2026()));
    let res = send(&app_with(source), "GET").await;
    assert_problem(&res, ProblemType::WeatherUnavailable);
}

#[tokio::test]
async fn s2_503_weather_unavailable_when_upstream_json_is_malformed() {
    // 16 days that started three days ago: 13 from today.
    let too_few = forecast_from(today() - Days::new(3), probabilities());
    for body in [
        b"<html>Bad gateway</html>".to_vec(),
        b"{\"daily\":{\"time\":[]}}".to_vec(),
        too_few,
    ] {
        let res = send(&app_with(FixedWeatherSource::new(Ok(body))), "GET").await;
        assert_problem(&res, ProblemType::WeatherUnavailable);
    }
}

// ---------- section 3: the Weather resource ----------

#[tokio::test]
async fn s3_200_has_14_days_mapped_from_the_upstream_json() {
    let res = send(&app(), "GET").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.headers["content-type"], "application/json");
    assert!(res.headers.get("cache-control").is_none());
    let w = &res.json;
    assert_eq!(
        w["location"],
        json!({
            "name": "TP. Hồ Chí Minh",
            "lat": 10.7769,
            "lon": 106.7009,
            "timezone": "Asia/Ho_Chi_Minh"
        })
    );
    assert_eq!(w["holidaysAvailable"], true);
    let days = w["days"].as_array().unwrap();
    assert_eq!(days.len(), 14, "16 fetched, 14 answered");
    for (i, d) in days.iter().enumerate() {
        assert_eq!(
            d["day"],
            ymd(day(i as u64)),
            "days are consecutive from today"
        );
    }
    assert_eq!(
        days[0],
        json!({
            "day": "2026-12-30",
            "weatherCode": 61,
            "summary": "Mưa nhẹ",
            "rainProbabilityMax": 70,
            "precipitationMm": 4.2,
            "tempMaxC": 31.5,
            "tempMinC": 24.1,
            "rainy": true,
            "holiday": null
        })
    );
    assert_eq!(days[1]["summary"], "Có mây");
    assert_eq!(days[2]["precipitationMm"], 0.0, "null rain is 0");
    assert_eq!(days[6]["rainProbabilityMax"], 0, "null probability is 0");
    assert_eq!(days[13]["weatherCode"], 199);
    assert_eq!(days[13]["summary"], "Không rõ", "an unknown code");
    assert_eq!(days[13]["tempMaxC"], Value::Null);
    assert_eq!(days[13]["tempMinC"], Value::Null);
}

#[tokio::test]
async fn s3_rainy_is_true_from_60_percent() {
    let res = send(&app(), "GET").await;
    let days = res.json["days"].as_array().unwrap();
    let pairs: Vec<(u64, bool)> = days
        .iter()
        .map(|d| {
            (
                d["rainProbabilityMax"].as_u64().unwrap(),
                d["rainy"].as_bool().unwrap(),
            )
        })
        .collect();
    for (p, rainy) in &pairs {
        assert_eq!(*rainy, *p >= 60, "probability {p}");
    }
    assert!(pairs.contains(&(59, false)));
    assert!(pairs.contains(&(60, true)));
}

#[tokio::test]
async fn s3_holiday_is_attached_to_its_day() {
    let res = send(&app(), "GET").await;
    let days = res.json["days"].as_array().unwrap();
    assert_eq!(days[2]["day"], "2027-01-01");
    assert_eq!(
        days[2]["holiday"],
        json!({ "name": "Tết Dương lịch", "nameEn": "New Year's Day" }),
        "next year's holiday, the first of two on one day"
    );
    assert_eq!(
        days[3]["holiday"],
        Value::Null,
        "a regional holiday is not national"
    );
    let with_holiday = days.iter().filter(|d| !d["holiday"].is_null()).count();
    assert_eq!(with_holiday, 1);
}

#[tokio::test]
async fn s3_holidays_unavailable_keeps_the_forecast() {
    // 2027 never answers: the days span it, so no holidays at all.
    let source = FixedWeatherSource::new(Ok(forecast())).with_holidays(2026, Ok(holidays_2026()));
    let res = send(&app_with(source), "GET").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(res.json["holidaysAvailable"], false);
    let days = res.json["days"].as_array().unwrap();
    assert_eq!(days.len(), 14);
    assert!(days.iter().all(|d| d["holiday"].is_null()));
}

// ---------- section 4.1: GET /weather ----------

#[tokio::test]
async fn s4_1_head_answers_like_get_without_a_body() {
    let res = send(&app(), "HEAD").await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.headers["content-type"], "application/json");
    assert_eq!(res.json, Value::Null);
}

#[tokio::test]
async fn s4_1_step1_cached_copy_served_within_the_hour() {
    let source = Arc::new(source());
    let clock = TestClock::new();
    let app = app_at(source.clone(), &clock);
    assert_eq!(send(&app, "GET").await.status, StatusCode::OK);
    clock.advance(TimeDelta::minutes(15));
    let res = send(&app, "GET").await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(source.forecast_calls(), 1, "the source is asked once");
}

#[tokio::test]
async fn s4_1_step1_copy_fetched_at_23_40_is_resliced_after_midnight() {
    let source = Arc::new(source());
    let clock = TestClock::new();
    let app = app_at(source.clone(), &clock);
    let before = send(&app, "GET").await;
    assert_eq!(first_day(&before), "2026-12-30");

    clock.advance(TimeDelta::minutes(30)); // 00:10 on the 31st
    let after = send(&app, "GET").await;
    assert_eq!(after.status, StatusCode::OK);
    assert_eq!(source.forecast_calls(), 1, "still the same copy");
    assert_eq!(first_day(&after), "2026-12-31", "days[0] is the new today");
    let days = after.json["days"].as_array().unwrap();
    assert_eq!(days.len(), 14);
    assert_eq!(days[13]["day"], "2027-01-13");
    assert_eq!(days[1]["holiday"]["name"], "Tết Dương lịch");
}

#[tokio::test]
async fn s4_1_step2_failing_source_serves_a_copy_that_still_covers_14_days() {
    let source = Arc::new(source());
    let clock = TestClock::new();
    let app = app_at(source.clone(), &clock);
    assert_eq!(send(&app, "GET").await.status, StatusCode::OK);

    source.set_forecast(Err(SourceError("503".into())));
    clock.advance(TimeDelta::days(2)); // 1 January: 14 days to the 14th, the copy's last
    let res = send(&app, "GET").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(
        source.forecast_calls(),
        2,
        "past the hour the source is asked"
    );
    assert_eq!(first_day(&res), "2027-01-01");
    assert_eq!(res.json["days"].as_array().unwrap().len(), 14);
}

#[tokio::test]
async fn s4_1_step2_failing_source_and_a_copy_short_of_14_days_is_503() {
    let source = Arc::new(source());
    let clock = TestClock::new();
    let app = app_at(source.clone(), &clock);
    assert_eq!(send(&app, "GET").await.status, StatusCode::OK);

    source.set_forecast(Err(SourceError("503".into())));
    clock.advance(TimeDelta::days(3)); // 2 January: the copy ends on the 14th, a day short
    let res = send(&app, "GET").await;
    assert_problem(&res, ProblemType::WeatherUnavailable);
}

#[tokio::test]
async fn s4_1_a_failed_holiday_refresh_reuses_the_last_holidays() {
    let source = Arc::new(source());
    let clock = TestClock::new();
    let app = app_at(source.clone(), &clock);
    assert_eq!(send(&app, "GET").await.json["holidaysAvailable"], true);

    source.set_holidays(2026, Err(SourceError("503".into())));
    source.set_holidays(2027, Err(SourceError("503".into())));
    let calls = source.holiday_calls();
    clock.advance(TimeDelta::hours(2)); // 01:40 on the 31st
    let res = send(&app, "GET").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.json);
    assert_eq!(source.forecast_calls(), 2);
    assert!(
        source.holiday_calls() > calls,
        "the holidays were asked again"
    );
    assert_eq!(res.json["holidaysAvailable"], true);
    assert_eq!(first_day(&res), "2026-12-31");
    assert_eq!(res.json["days"][1]["holiday"]["nameEn"], "New Year's Day");
}
