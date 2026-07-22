//! `AircraftProvider` implementation talking to ADS-B Exchange's v2 REST API
//! (FR6, FR7 -- the confirmed v0.1 primary provider).
//!
//! API shape researched live for this story against `adsbexchange.com`'s own
//! docs (base URL, `api-auth` header, per-aircraft field names) plus a
//! compatible fork's docs for the specific `lat/lon/dist` endpoint, which
//! ADS-B Exchange's own pages don't document directly. This v2 endpoint is
//! flagged deprecated in favor of v3, whose exact path isn't confirmed
//! anywhere in planning docs or this story's research -- implemented
//! against v2 (confirmed functional) rather than guessing v3's shape.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::{DateTime, Utc};

use crate::domain::NormalizedAircraft;
use crate::ports::{AircraftProvider, ProviderError};

const BASE_URL: &str = "https://gateway.adsbexchange.com";
/// ADS-B Exchange's documented max for the `dist` query parameter.
const MAX_DIST_NM: f64 = 250.0;
const KM_TO_NM: f64 = 0.539957;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
/// Read once at construction, not from `Config` -- secrets don't belong in
/// the plaintext TOML config the way user-facing settings do.
const API_KEY_ENV_VAR: &str = "FLIGHTSCOPE_ADSBX_API_KEY";

/// This endpoint's response is `{"ac": [...]}` only -- no `now`/`msg`/`total`
/// wrapper fields (unlike ADS-B Exchange's other v2 endpoints).
#[derive(Debug, serde::Deserialize)]
struct AdsbExchangeResponse {
    ac: Vec<RawAircraft>,
}

#[derive(Debug, Default, serde::Deserialize)]
struct RawAircraft {
    hex: Option<String>,
    flight: Option<String>,
    r: Option<String>,
    t: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    /// Raw JSON value, not `Option<f64>` -- `alt_baro` is a number in feet
    /// *or* the literal string `"ground"` (confirmed during this story's
    /// live API research). Interpreted permissively by `parse_alt_baro`
    /// rather than a hard-failing custom `Deserialize` impl, so one
    /// aircraft's unexpected shape doesn't fail this whole batch.
    alt_baro: Option<serde_json::Value>,
    gs: Option<f64>,
    track: Option<f64>,
    baro_rate: Option<f64>,
    geom_rate: Option<f64>,
    squawk: Option<String>,
    category: Option<String>,
    /// Seconds since the last message from this aircraft -- used to compute
    /// `data_timestamp`.
    seen: Option<f64>,
}

pub struct AdsbExchangeSource {
    client: reqwest::Client,
    api_key: Option<String>,
    /// Set once the "configured radius exceeds ADS-B Exchange's 250 NM max"
    /// warning has been logged, so it doesn't repeat every poll tick.
    clamp_warned: AtomicBool,
}

impl AdsbExchangeSource {
    pub fn new() -> Self {
        let api_key = std::env::var(API_KEY_ENV_VAR).ok();
        if api_key.is_none() {
            // Logged once here at construction, not inside `fetch()` --
            // fetch() runs every `refresh_interval_s`, this shouldn't spam.
            log::warn!(
                "{API_KEY_ENV_VAR} is not set -- ADS-B Exchange fetches will be skipped until it's configured"
            );
        }
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .unwrap_or_else(|err| {
                // Every other fallible path in this story logs and degrades
                // gracefully rather than panicking -- fall back to reqwest's
                // own default client (used internally by `Client::new()`)
                // instead of `.expect()`-ing this into a thread-killing panic.
                log::warn!(
                    "Failed to build a reqwest client with a custom timeout ({err}); falling back to reqwest's default client"
                );
                reqwest::Client::new()
            });
        Self {
            client,
            api_key,
            clamp_warned: AtomicBool::new(false),
        }
    }

    /// Converts a detection radius in km to the nautical miles ADS-B
    /// Exchange's `dist` parameter expects, clamped to the API's 250 NM max.
    /// A custom radius (FR5 allows any positive value) can legitimately
    /// exceed that; the resulting warning is logged only once (not every
    /// poll tick) via `clamp_warned`.
    fn clamp_dist_nm(&self, radius_km: f64) -> f64 {
        let dist_nm = radius_km * KM_TO_NM;
        if dist_nm > MAX_DIST_NM {
            if !self.clamp_warned.swap(true, Ordering::Relaxed) {
                log::warn!(
                    "Configured detection radius ({radius_km} km / {dist_nm:.1} NM) exceeds ADS-B Exchange's {MAX_DIST_NM} NM max; clamping"
                );
            }
            MAX_DIST_NM
        } else {
            dist_nm
        }
    }
}

impl Default for AdsbExchangeSource {
    fn default() -> Self {
        Self::new()
    }
}

impl AircraftProvider for AdsbExchangeSource {
    fn name(&self) -> &'static str {
        "adsb_exchange"
    }

    async fn fetch(
        &self,
        latitude: f64,
        longitude: f64,
        radius_km: f64,
    ) -> Result<Vec<NormalizedAircraft>, ProviderError> {
        let Some(api_key) = &self.api_key else {
            return Err(ProviderError::Unavailable);
        };

        let dist_nm = self.clamp_dist_nm(radius_km);
        // Rounded rather than full `f64` precision -- six decimal places on
        // lat/lon is sub-meter precision, far more than this query needs,
        // and avoids embedding floating-point artifacts in the request URL.
        let url = format!(
            "{BASE_URL}/api/aircraft/v2/lat/{latitude:.6}/lon/{longitude:.6}/dist/{dist_nm:.2}"
        );

        let response = self
            .client
            .get(&url)
            .header("api-auth", api_key)
            .send()
            .await
            .map_err(|err| {
                log::warn!("ADS-B Exchange request failed: {err}");
                ProviderError::Unavailable
            })?;

        if let Some(err) = map_error_status(response.status()) {
            return Err(err);
        }

        let parsed: AdsbExchangeResponse = response.json().await.map_err(|err| {
            log::warn!("Failed to parse ADS-B Exchange response: {err}");
            ProviderError::MalformedResponse
        })?;

        let now = Utc::now();
        Ok(parsed
            .ac
            .into_iter()
            .filter_map(|raw| normalize(raw, now))
            .collect())
    }
}

/// Maps a response status to the error the caller should short-circuit on,
/// or `None` for a status this adapter should proceed to parse the body of.
/// A pure, directly-testable function -- the exact branching a status-code
/// typo or inverted condition would silently break.
fn map_error_status(status: reqwest::StatusCode) -> Option<ProviderError> {
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        Some(ProviderError::RateLimited)
    } else if !status.is_success() {
        // Any other non-success status (including 401/403 for a bad/missing
        // key -- see the `ProviderError` doc comment on the missing
        // `PermissionDenied` variant) maps to `Unavailable`.
        Some(ProviderError::Unavailable)
    } else {
        None
    }
}

/// Permissive by design: any value besides a number or `"ground"` maps to
/// `None` (altitude unknown) rather than failing deserialization for the
/// entire batch -- one aircraft's malformed field shouldn't discard every
/// other aircraft in the same response.
fn parse_alt_baro(value: Option<serde_json::Value>) -> Option<f64> {
    match value {
        Some(serde_json::Value::Number(n)) => n.as_f64(),
        Some(serde_json::Value::String(s)) if s == "ground" => Some(0.0),
        _ => None,
    }
}

/// A record missing its identity (`hex`) or position (`lat`/`lon`) is
/// dropped rather than surfaced as a malformed-response error for the whole
/// batch -- one bad record in an otherwise-good response shouldn't discard
/// every other aircraft in it.
fn normalize(raw: RawAircraft, now: DateTime<Utc>) -> Option<NormalizedAircraft> {
    let icao_hex = raw.hex?;
    let latitude = raw.lat?;
    let longitude = raw.lon?;

    let altitude_ft = parse_alt_baro(raw.alt_baro);
    let vertical_speed_fpm = raw.baro_rate.or(raw.geom_rate);
    // `flight` is space-padded to 8 chars per ADS-B Exchange's own field docs.
    let callsign = raw
        .flight
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    // A negative, NaN, or non-finite `seen` can't represent a real elapsed
    // time -- fall back to `now`, same as when `seen` is absent entirely,
    // rather than producing a nonsensical (possibly future) timestamp.
    let data_timestamp = raw
        .seen
        .filter(|s| s.is_finite() && *s >= 0.0)
        .map(|seconds_ago| now - chrono::Duration::milliseconds((seconds_ago * 1000.0) as i64))
        .unwrap_or(now);

    Some(NormalizedAircraft {
        icao_hex,
        callsign,
        registration: raw.r,
        aircraft_type: raw.t,
        manufacturer: None,
        operator: None,
        origin: None,
        destination: None,
        airline: None,
        latitude,
        longitude,
        altitude_ft,
        ground_speed_kt: raw.gs,
        vertical_speed_fpm,
        heading_deg: raw.track,
        squawk: raw.squawk,
        category: raw.category,
        data_timestamp,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("current-thread runtime should build")
            .block_on(f)
    }

    fn test_source(api_key: Option<&str>) -> AdsbExchangeSource {
        AdsbExchangeSource {
            client: reqwest::Client::new(),
            api_key: api_key.map(|s| s.to_string()),
            clamp_warned: AtomicBool::new(false),
        }
    }

    #[test]
    fn name_is_adsb_exchange() {
        assert_eq!(AdsbExchangeSource::new().name(), "adsb_exchange");
    }

    #[test]
    fn clamp_dist_nm_passes_through_values_within_range() {
        let source = test_source(None);
        assert!((source.clamp_dist_nm(50.0) - 26.997_85).abs() < 0.01);
    }

    #[test]
    fn clamp_dist_nm_clamps_values_over_the_api_max() {
        // 500km is well past 250 NM (~463km).
        let source = test_source(None);
        assert_eq!(source.clamp_dist_nm(500.0), MAX_DIST_NM);
    }

    #[test]
    fn clamp_dist_nm_warns_only_once() {
        let source = test_source(None);
        assert_eq!(source.clamp_dist_nm(500.0), MAX_DIST_NM);
        assert!(source.clamp_warned.load(Ordering::SeqCst));
        // Second over-the-cap call: flag stays set, clamping still correct
        // (log spam itself isn't observable from a unit test, but the
        // one-shot flag mechanics are).
        assert_eq!(source.clamp_dist_nm(500.0), MAX_DIST_NM);
    }

    #[test]
    fn map_error_status_maps_too_many_requests_to_rate_limited() {
        assert!(matches!(
            map_error_status(reqwest::StatusCode::TOO_MANY_REQUESTS),
            Some(ProviderError::RateLimited)
        ));
    }

    #[test]
    fn map_error_status_maps_other_failures_to_unavailable() {
        assert!(matches!(
            map_error_status(reqwest::StatusCode::UNAUTHORIZED),
            Some(ProviderError::Unavailable)
        ));
        assert!(matches!(
            map_error_status(reqwest::StatusCode::INTERNAL_SERVER_ERROR),
            Some(ProviderError::Unavailable)
        ));
    }

    #[test]
    fn map_error_status_returns_none_for_success() {
        assert!(map_error_status(reqwest::StatusCode::OK).is_none());
    }

    fn sample_response() -> &'static str {
        r#"{
            "ac": [
                {
                    "hex": "a1b2c3",
                    "flight": "UAL123  ",
                    "r": "N12345",
                    "t": "B738",
                    "lat": 39.7392,
                    "lon": -104.9903,
                    "alt_baro": 35000,
                    "gs": 450.5,
                    "track": 270.0,
                    "baro_rate": -64,
                    "squawk": "1200",
                    "category": "A3",
                    "seen": 1.2
                },
                {
                    "hex": "d4e5f6",
                    "flight": "N54321  ",
                    "lat": 39.8,
                    "lon": -105.0,
                    "alt_baro": "ground",
                    "seen": 0.5
                },
                {
                    "hex": "missing-position"
                }
            ]
        }"#
    }

    #[test]
    fn realistic_multi_aircraft_response_parses() {
        let parsed: AdsbExchangeResponse =
            serde_json::from_str(sample_response()).expect("sample response should parse");
        assert_eq!(parsed.ac.len(), 3);
        assert_eq!(parsed.ac[0].hex.as_deref(), Some("a1b2c3"));
        assert_eq!(parsed.ac[0].gs, Some(450.5));
    }

    #[test]
    fn normalize_maps_a_full_airborne_record() {
        let parsed: AdsbExchangeResponse =
            serde_json::from_str(sample_response()).expect("sample response should parse");
        let now = Utc::now();
        let aircraft = normalize(parsed.ac.into_iter().next().unwrap(), now)
            .expect("full record should normalize");
        assert_eq!(aircraft.icao_hex, "a1b2c3");
        assert_eq!(aircraft.callsign, Some("UAL123".to_string()));
        assert_eq!(aircraft.registration, Some("N12345".to_string()));
        assert_eq!(aircraft.altitude_ft, Some(35000.0));
        assert_eq!(aircraft.ground_speed_kt, Some(450.5));
        assert_eq!(aircraft.vertical_speed_fpm, Some(-64.0));
        // Scope-boundary fields (AC #5) are always None this story.
        assert_eq!(aircraft.manufacturer, None);
        assert_eq!(aircraft.operator, None);
        assert_eq!(aircraft.origin, None);
        assert_eq!(aircraft.destination, None);
        assert_eq!(aircraft.airline, None);
    }

    #[test]
    fn normalize_maps_ground_alt_baro_to_zero_feet() {
        let parsed: AdsbExchangeResponse =
            serde_json::from_str(sample_response()).expect("sample response should parse");
        let now = Utc::now();
        let aircraft = normalize(parsed.ac.into_iter().nth(1).unwrap(), now)
            .expect("ground record should normalize");
        assert_eq!(aircraft.altitude_ft, Some(0.0));
        // t/category/squawk/track/gs/baro_rate are all absent in this fixture.
        assert_eq!(aircraft.aircraft_type, None);
        assert_eq!(aircraft.category, None);
    }

    #[test]
    fn normalize_drops_a_record_missing_position() {
        let parsed: AdsbExchangeResponse =
            serde_json::from_str(sample_response()).expect("sample response should parse");
        let now = Utc::now();
        let aircraft = normalize(parsed.ac.into_iter().nth(2).unwrap(), now);
        assert!(aircraft.is_none());
    }

    #[test]
    fn full_batch_normalization_drops_only_the_bad_record() {
        let parsed: AdsbExchangeResponse =
            serde_json::from_str(sample_response()).expect("sample response should parse");
        let now = Utc::now();
        let aircraft: Vec<_> = parsed
            .ac
            .into_iter()
            .filter_map(|raw| normalize(raw, now))
            .collect();
        assert_eq!(aircraft.len(), 2);
    }

    #[test]
    fn malformed_alt_baro_does_not_fail_the_whole_batch() {
        let response = r#"{
            "ac": [
                {"hex": "abc123", "lat": 1.0, "lon": 2.0, "alt_baro": true},
                {"hex": "def456", "lat": 3.0, "lon": 4.0, "alt_baro": 35000}
            ]
        }"#;
        let parsed: AdsbExchangeResponse = serde_json::from_str(response)
            .expect("a response with an unexpected alt_baro shape should still parse");
        assert_eq!(parsed.ac.len(), 2);

        let now = Utc::now();
        let aircraft: Vec<_> = parsed
            .ac
            .into_iter()
            .filter_map(|raw| normalize(raw, now))
            .collect();
        assert_eq!(
            aircraft.len(),
            2,
            "both records should survive normalization"
        );
        assert_eq!(
            aircraft[0].altitude_ft, None,
            "malformed alt_baro -> unknown, not a hard failure"
        );
        assert_eq!(aircraft[1].altitude_ft, Some(35000.0));
    }

    #[test]
    fn negative_seen_does_not_produce_a_future_timestamp() {
        let raw = RawAircraft {
            hex: Some("abc123".to_string()),
            lat: Some(1.0),
            lon: Some(2.0),
            seen: Some(-5.0),
            ..Default::default()
        };
        let now = Utc::now();
        let aircraft = normalize(raw, now).expect("valid position should normalize");
        assert_eq!(aircraft.data_timestamp, now);
    }

    #[test]
    fn non_finite_seen_does_not_produce_a_nonsensical_timestamp() {
        let raw = RawAircraft {
            hex: Some("abc123".to_string()),
            lat: Some(1.0),
            lon: Some(2.0),
            seen: Some(f64::NAN),
            ..Default::default()
        };
        let now = Utc::now();
        let aircraft = normalize(raw, now).expect("valid position should normalize");
        assert_eq!(aircraft.data_timestamp, now);
    }

    #[test]
    fn vertical_speed_falls_back_to_geom_rate_when_baro_rate_absent() {
        let raw = RawAircraft {
            hex: Some("abc123".to_string()),
            lat: Some(1.0),
            lon: Some(2.0),
            baro_rate: None,
            geom_rate: Some(-32.0),
            ..Default::default()
        };
        let now = Utc::now();
        let aircraft = normalize(raw, now).expect("valid position should normalize");
        assert_eq!(aircraft.vertical_speed_fpm, Some(-32.0));
    }

    #[test]
    fn fetch_without_an_api_key_returns_unavailable_without_any_network_call() {
        // Constructed directly (bypassing `new()`/the env var) so this test
        // doesn't depend on the outer environment's actual key.
        let source = test_source(None);
        let result = block_on(source.fetch(0.0, 0.0, 50.0));
        assert!(matches!(result, Err(ProviderError::Unavailable)));
    }
}
