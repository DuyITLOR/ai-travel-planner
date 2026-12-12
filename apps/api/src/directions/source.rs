//! Where road routes come from (docs/contract/directions.md). A source hands back OSRM's raw
//! body; `directions::parse_osrm` reads it, so the tests' `FixedRouteSource` exercises the same
//! parsing as OSRM does.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

pub use crate::weather::source::{SourceError, SourceFuture};

/// The contract's limit on OSRM: past 5 s it counts as failed (section 2).
pub const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(5);

/// The most an OSRM answer may weigh (contract section 2). 5000 points of GeoJSON are about
/// 120 KiB; the rest is headroom for OSRM's legs and waypoints.
pub const MAX_UPSTREAM_BYTES: usize = 1024 * 1024;

/// The public OSRM server, used when `OSRM_URL` is not set. It only has the car profile.
pub const DEFAULT_OSRM_URL: &str = "https://router.project-osrm.org";

pub trait RouteSource: Send + Sync {
    /// The driving route through `coords`, each `(lon, lat)`, in order.
    fn route(&self, coords: &[(f64, f64)]) -> SourceFuture<'_>;
}

/// What the api calls itself on OSRM requests.
const USER_AGENT: &str = concat!("atp-api/", env!("CARGO_PKG_VERSION"));

/// An OSRM server's `route` service with the `driving` profile.
pub struct OsrmSource {
    base_url: String,
    /// `None` when the TLS client could not be built; every call then fails as unavailable.
    client: Option<reqwest::Client>,
}

impl OsrmSource {
    /// Builds the client once; sends nothing.
    pub fn new(base_url: &str) -> Self {
        // reqwest is built with `rustls-no-provider`: install ring first, as `agent/llm.rs`
        // does. A second install returns Err and is harmless.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .timeout(UPSTREAM_TIMEOUT)
            // The public OSRM server's usage policy asks clients to name their application;
            // anonymous library traffic may be throttled or blocked.
            .user_agent(USER_AGENT)
            .build()
            .inspect_err(|e| tracing::error!(error = %e, "building the OSRM client"))
            .ok();
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            client,
        }
    }

    /// The coordinates are numbers read from `places`, never text from the request, so the
    /// path cannot carry anything but `lon,lat;lon,lat`.
    fn url(&self, coords: &[(f64, f64)]) -> String {
        let path = coords
            .iter()
            .map(|(lon, lat)| format!("{lon},{lat}"))
            .collect::<Vec<_>>()
            .join(";");
        format!(
            "{}/route/v1/driving/{path}?overview=full&geometries=geojson",
            self.base_url
        )
    }

    async fn fetch(&self, url: String) -> Result<Vec<u8>, SourceError> {
        let client = self
            .client
            .as_ref()
            .ok_or_else(|| SourceError("the OSRM client could not be built".into()))?;
        let res = client
            .get(&url)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|e| SourceError(format!("OSRM unreachable: {e}")))?;
        // OSRM answers 400 with a JSON `code` for "no route"; that is still a failure here.
        let status = res.status();
        if !status.is_success() {
            return Err(SourceError(format!("OSRM answered {status}")));
        }
        read_capped(res).await
    }
}

impl RouteSource for OsrmSource {
    fn route(&self, coords: &[(f64, f64)]) -> SourceFuture<'_> {
        if coords
            .iter()
            .any(|(lon, lat)| !lon.is_finite() || !lat.is_finite())
        {
            return Box::pin(async { Err(SourceError("a coordinate is not finite".into())) });
        }
        Box::pin(self.fetch(self.url(coords)))
    }
}

/// The body, refused once it is over `MAX_UPSTREAM_BYTES`. A copy of the weather source's
/// reader with this endpoint's own limit.
async fn read_capped(mut res: reqwest::Response) -> Result<Vec<u8>, SourceError> {
    let too_big = || SourceError(format!("OSRM answer over {MAX_UPSTREAM_BYTES} bytes"));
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
        .map_err(|e| SourceError(format!("reading the OSRM answer: {e}")))?
    {
        if out.len().saturating_add(chunk.len()) > MAX_UPSTREAM_BYTES {
            return Err(too_big());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// A source for tests: a fixed raw body, replaceable between calls, no network.
pub struct FixedRouteSource {
    body: Mutex<Result<Vec<u8>, SourceError>>,
    last: Mutex<Vec<(f64, f64)>>,
    calls: AtomicUsize,
}

impl FixedRouteSource {
    pub fn new(body: Result<Vec<u8>, SourceError>) -> Self {
        Self {
            body: Mutex::new(body),
            last: Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
        }
    }

    pub fn set_body(&self, body: Result<Vec<u8>, SourceError>) {
        *self.body.lock().unwrap_or_else(|e| e.into_inner()) = body;
    }

    /// How many times a route was asked for.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// The `(lon, lat)` pairs of the last call.
    pub fn last_coords(&self) -> Vec<(f64, f64)> {
        self.last.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl RouteSource for FixedRouteSource {
    fn route(&self, coords: &[(f64, f64)]) -> SourceFuture<'_> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = coords.to_vec();
        let answer = self.body.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Box::pin(async move { answer })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_url_is_lon_lat_pairs_from_numbers() {
        let source = OsrmSource::new("http://osrm.test/");
        assert_eq!(
            source.url(&[(106.69921, 10.77965), (106.7, 10.8)]),
            "http://osrm.test/route/v1/driving/106.69921,10.77965;106.7,10.8?overview=full&geometries=geojson"
        );
    }
}
