//! Road routes between the stops of an itinerary day, `GET /directions`
//! (docs/contract/directions.md): the rules of `places` (section 4.1), the response view
//! (section 3), the reading of OSRM's JSON onto it, and the 7-day cache (section 1).

pub mod source;
pub mod store;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use chrono::{DateTime, TimeDelta, Utc};
use serde::Serialize;
use serde_json::Value;
use tokio::time::timeout;

use self::{
    source::{RouteSource, UPSTREAM_TIMEOUT},
    store::{PlaceCoords, StoreError},
};
use crate::{notebook::model::is_place_id, weather::Clock};

/// Fewest stops in a request: a route needs two ends (contract section 4.1).
pub const MIN_PLACES: usize = 2;
/// Most stops in a request: the most one itinerary day holds (`ITINERARY_STOPS_MAX`).
pub const MAX_PLACES: usize = 12;
/// Most points in a route's `coordinates` (contract section 3).
pub const MAX_POINTS: usize = 5000;
/// A route is served from the cache this long (contract section 1).
pub const CACHE_FOR: TimeDelta = TimeDelta::days(7);
/// Most routes the cache holds; when full, the oldest goes (contract section 1).
pub const CACHE_MAX: usize = 1000;

/// The largest integer a JavaScript client reads exactly, 2^53 − 1.
const MAX_SAFE_INT: f64 = 9_007_199_254_740_991.0;

/// The ids of `places`, split on commas and checked against contract section 4.1. The error is
/// the `detail` of the one `errors` entry.
pub fn parse_places(value: &str) -> Result<Vec<String>, &'static str> {
    let ids: Vec<String> = value.split(',').map(str::to_string).collect();
    if ids.len() < MIN_PLACES || ids.len() > MAX_PLACES {
        return Err("Give 2 to 12 place ids, separated by commas.");
    }
    if !ids.iter().all(|id| is_place_id(id)) {
        return Err("Each place id is `p` and 3 digits.");
    }
    if ids.windows(2).any(|w| w.first() == w.get(1)) {
        return Err("The same place cannot be given twice in a row.");
    }
    Ok(ids)
}

/// The Directions resource of contract section 3.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectionsView {
    pub places: Vec<String>,
    pub distance_m: i64,
    pub duration_s: i64,
    /// `[lon, lat]` pairs.
    pub coordinates: Vec<[f64; 2]>,
}

/// A route as read from OSRM, before it is tied to the ids asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub distance_m: i64,
    pub duration_s: i64,
    pub coordinates: Vec<[f64; 2]>,
}

/// Why there is no route to give. Each maps onto one problem type of contract section 2.
#[derive(Debug, Clone, PartialEq)]
pub enum DirectionsFailure {
    /// A well-formed id with no place behind it.
    PlaceNotFound(String),
    DatabaseUnavailable,
    /// OSRM failed, timed out or answered something unusable. Logged, never sent.
    Unavailable(String),
    /// A bug. Logged, never sent.
    Internal(String),
}

fn malformed(why: &str) -> DirectionsFailure {
    DirectionsFailure::Unavailable(format!("malformed OSRM answer: {why}"))
}

/// A whole number of metres or seconds, 0..=2^53 − 1.
fn whole(v: Option<&Value>, name: &str) -> Result<i64, DirectionsFailure> {
    let x = v
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite() && *x >= 0.0)
        .ok_or_else(|| malformed(&format!("`{name}` is not a number ≥ 0")))?;
    // Rounded and clamped to 0..=2^53 − 1, so the value is a whole number an f64 holds
    // exactly and the cast loses nothing.
    Ok(x.round().min(MAX_SAFE_INT) as i64)
}

fn point(v: &Value) -> Option<[f64; 2]> {
    let [lon, lat] = v.as_array()?.as_slice() else {
        return None;
    };
    let (lon, lat) = (lon.as_f64()?, lat.as_f64()?);
    ((-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat)).then_some([lon, lat])
}

/// Reads `routes[0]` of OSRM's `route` answer. A `code` other than `"Ok"`, a missing member,
/// a point out of range, or fewer than 2 or more than 5000 points is a failure (contract
/// section 2, `directions-unavailable`).
pub fn parse_osrm(body: &[u8]) -> Result<Route, DirectionsFailure> {
    let root: Value = serde_json::from_slice(body).map_err(|_| malformed("not JSON"))?;
    match root.get("code").and_then(Value::as_str) {
        Some("Ok") => {}
        Some(code) => {
            return Err(DirectionsFailure::Unavailable(format!(
                "OSRM answered code {code}"
            )));
        }
        None => return Err(malformed("no `code`")),
    }
    let route = root
        .get("routes")
        .and_then(Value::as_array)
        .and_then(|r| r.first())
        .ok_or_else(|| malformed("no route"))?;
    let points = route
        .get("geometry")
        .and_then(|g| g.get("coordinates"))
        .and_then(Value::as_array)
        .ok_or_else(|| malformed("no `geometry.coordinates`"))?;
    if points.len() < 2 || points.len() > MAX_POINTS {
        return Err(malformed(
            "the route has fewer than 2 or more than 5000 points",
        ));
    }
    let coordinates = points
        .iter()
        .map(point)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| malformed("a point is not [lon, lat] in range"))?;
    Ok(Route {
        distance_m: whole(route.get("distance"), "distance")?,
        duration_s: whole(route.get("duration"), "duration")?,
        coordinates,
    })
}

/// Routes already asked for, in front of the place coordinates and a route source.
pub struct CachedDirections {
    source: Arc<dyn RouteSource>,
    coords: Arc<dyn PlaceCoords>,
    clock: Clock,
    /// The comma-joined ids → when the route was fetched, and the answer.
    entries: Mutex<HashMap<String, (DateTime<Utc>, DirectionsView)>>,
}

impl CachedDirections {
    pub fn new(source: Arc<dyn RouteSource>, coords: Arc<dyn PlaceCoords>, clock: Clock) -> Self {
        Self {
            source,
            coords,
            clock,
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// Contract section 4.1, steps 3 and 4, for ids that passed `parse_places`.
    pub async fn get(&self, ids: &[String]) -> Result<DirectionsView, DirectionsFailure> {
        // 3. Every id is a place.
        let found = self.coords.coords(ids).await.map_err(|e| match e {
            StoreError::Unavailable => DirectionsFailure::DatabaseUnavailable,
            StoreError::Internal(msg) => DirectionsFailure::Internal(msg),
        })?;
        let by_id: HashMap<&str, (f64, f64)> = found
            .iter()
            .map(|(id, lat, lon)| (id.as_str(), (*lon, *lat)))
            .collect();
        let mut path = Vec::with_capacity(ids.len());
        for id in ids {
            let lon_lat = by_id
                .get(id.as_str())
                .ok_or_else(|| DirectionsFailure::PlaceNotFound(id.clone()))?;
            path.push(*lon_lat);
        }

        // 4. The cache, or OSRM.
        let key = ids.join(",");
        let now = (self.clock)();
        if let Some(view) = self.stored(&key, now) {
            return Ok(view);
        }
        let body = timeout(UPSTREAM_TIMEOUT, self.source.route(&path))
            .await
            .map_err(|_| DirectionsFailure::Unavailable("OSRM timed out".into()))?
            .map_err(|e| DirectionsFailure::Unavailable(e.to_string()))?;
        let route = parse_osrm(&body)?;
        let view = DirectionsView {
            places: ids.to_vec(),
            distance_m: route.distance_m,
            duration_s: route.duration_s,
            coordinates: route.coordinates,
        };
        self.store(key, now, view.clone());
        Ok(view)
    }

    fn stored(&self, key: &str, now: DateTime<Utc>) -> Option<DirectionsView> {
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let (at, view) = entries.get(key)?;
        (now.signed_duration_since(*at) < CACHE_FOR).then(|| view.clone())
    }

    /// Keeps a good answer. When full, expired routes go first, then the oldest.
    fn store(&self, key: String, now: DateTime<Utc>, view: DirectionsView) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if !entries.contains_key(&key) && entries.len() >= CACHE_MAX {
            entries.retain(|_, (at, _)| now.signed_duration_since(*at) < CACHE_FOR);
            if entries.len() >= CACHE_MAX
                && let Some(oldest) = entries
                    .iter()
                    .min_by_key(|(_, (at, _))| *at)
                    .map(|(k, _)| k.clone())
            {
                entries.remove(&oldest);
            }
        }
        entries.insert(key, (now, view));
    }
}

#[cfg(test)]
mod tests {
    use super::{source::FixedRouteSource, store::InMemoryPlaceCoords, *};
    use serde_json::json;

    fn osrm(points: usize) -> Vec<u8> {
        let coordinates: Vec<[f64; 2]> = (0..points)
            .map(|i| {
                [
                    106.7 + f64::from(u32::try_from(i).unwrap_or(0)) * 1e-5,
                    10.77,
                ]
            })
            .collect();
        json!({
            "code": "Ok",
            "routes": [{ "distance": 5230.4, "duration": 839.6,
                         "geometry": { "type": "LineString", "coordinates": coordinates } }]
        })
        .to_string()
        .into_bytes()
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn places_follow_section_4_1() {
        assert_eq!(parse_places("p001,p004"), Ok(ids(&["p001", "p004"])));
        assert_eq!(
            parse_places("p001,p002,p001"),
            Ok(ids(&["p001", "p002", "p001"]))
        );
        for bad in [
            "",
            "p001",
            "p001,p001",
            "p001,,p002",
            "p001,P002",
            "p001,p0002",
            "p001, p002",
            "p001,p002,p003,p004,p005,p006,p007,p008,p009,p010,p011,p012,p013",
        ] {
            assert!(parse_places(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn osrm_numbers_are_rounded_and_points_checked() {
        let route = parse_osrm(&osrm(3)).expect("a route");
        assert_eq!((route.distance_m, route.duration_s), (5230, 840));
        assert_eq!(route.coordinates.len(), 3);
        assert!(parse_osrm(&osrm(MAX_POINTS)).is_ok());
        assert!(parse_osrm(&osrm(MAX_POINTS + 1)).is_err());
        assert!(parse_osrm(&osrm(1)).is_err());
        assert!(parse_osrm(b"{\"code\":\"NoRoute\",\"routes\":[]}").is_err());
        assert!(parse_osrm(b"not json").is_err());
        let far = json!({ "code": "Ok", "routes": [{ "distance": 1, "duration": 1,
            "geometry": { "coordinates": [[200.0, 10.0], [106.0, 10.0]] } }] });
        assert!(parse_osrm(far.to_string().as_bytes()).is_err());
    }

    /// Pair `i` is `(p{i % 500}, p{500 + i / 500})`: distinct for every `i`, never one id twice.
    fn pair(i: usize) -> Vec<String> {
        vec![format!("p{:03}", i % 500), format!("p{:03}", 500 + i / 500)]
    }

    #[tokio::test]
    async fn the_oldest_route_goes_when_the_cache_is_full() {
        let start = Utc::now();
        let tick = Arc::new(Mutex::new(start));
        let read = tick.clone();
        let clock: Clock = Arc::new(move || *read.lock().unwrap_or_else(|e| e.into_inner()));
        let coords = (0..1000).fold(InMemoryPlaceCoords::default(), |c, i| {
            c.with(&format!("p{i:03}"), 10.77, 106.7)
        });
        let source = Arc::new(FixedRouteSource::new(Ok(osrm(2))));
        let cache = CachedDirections::new(source.clone(), Arc::new(coords), clock);
        let mut at = start;
        for i in 0..=CACHE_MAX {
            at += TimeDelta::seconds(1);
            *tick.lock().unwrap_or_else(|e| e.into_inner()) = at;
            assert!(cache.get(&pair(i)).await.is_ok());
        }
        assert_eq!(source.calls(), CACHE_MAX + 1);
        // The newest is still held; the first, the oldest, was dropped.
        assert!(cache.get(&pair(CACHE_MAX)).await.is_ok());
        assert_eq!(source.calls(), CACHE_MAX + 1);
        assert!(cache.get(&pair(0)).await.is_ok());
        assert_eq!(source.calls(), CACHE_MAX + 2);
    }
}
