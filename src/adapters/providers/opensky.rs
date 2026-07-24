//! `AircraftProvider` implementation talking to OpenSky Network's REST API
//! (Epic 5, Story 5.1 -- builds the OpenSky half of FR-7's "ADS-B Exchange
//! primary, OpenSky fallback" scope that Story 1.3 deferred; this adapter is
//! not yet user-selectable -- user-facing provider selection, which
//! actually completes FR-7, lands in Story 5.2).
//!
//! Authenticates via OpenSky's OAuth2 client-credentials flow (the only
//! auth method OpenSky's REST API currently supports); credentials come
//! from `FLIGHTSCOPE_OPENSKY_API_CLIENT`/`FLIGHTSCOPE_OPENSKY_API_SECRET`,
//! never the TOML config (same "secrets don't belong in plaintext config"
//! precedent `adsb_exchange.rs` already set for its own API key). API shape
//! (endpoints, token expiry, bounding-box query params, 18-field state
//! vector schema, rate-limit behavior) verified against OpenSky's current
//! REST API documentation during this story's creation -- see the story
//! file's Dev Notes for the exact source.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};

use crate::domain::{self, NormalizedAircraft};
use crate::ports::{AircraftProvider, ProviderError};

const AUTH_URL: &str =
    "https://auth.opensky-network.org/auth/realms/opensky-network/protocol/openid-connect/token";
const STATES_URL: &str = "https://opensky-network.org/api/states/all";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
/// Read once at construction, not from `Config` -- secrets don't belong in
/// the plaintext TOML config the way user-facing settings do (same
/// precedent `adsb_exchange.rs`'s `API_KEY_ENV_VAR` already set).
const API_CLIENT_ENV_VAR: &str = "FLIGHTSCOPE_OPENSKY_API_CLIENT";
const API_SECRET_ENV_VAR: &str = "FLIGHTSCOPE_OPENSKY_API_SECRET";
/// Refresh the cached token this far ahead of its real server-side expiry,
/// so a fetch never races a token that's about to expire mid-request.
const TOKEN_REFRESH_HEADROOM: Duration = Duration::from_secs(30);
/// A generous upper bound on a token's reported lifetime -- far beyond
/// OpenSky's documented ~30 minute default, but bounded nonetheless, since
/// `Instant + Duration` panics on overflow: an unbounded, server-reported
/// `expires_in` fed straight into that addition would let a single
/// malformed/buggy token response silently kill the background polling
/// thread with no recovery.
const MAX_TOKEN_LIFETIME: Duration = Duration::from_secs(24 * 60 * 60);

// Deliberately not `Debug` -- these hold a live bearer token, and this
// codebase's own established secrets-hygiene precedent (`AdsbExchangeSource`
// never derives `Debug` on its struct holding `api_key`) says a secret must
// never be one accidental `{:?}` away from a log line.
#[derive(serde::Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
}

#[derive(Clone)]
struct TokenState {
    access_token: String,
    /// Already adjusted for `TOKEN_REFRESH_HEADROOM` at issuance -- see
    /// `compute_expiry`. `token_valid` compares directly against this, not
    /// against the raw server-reported expiry.
    expires_at: Instant,
}

/// Computes the locally-tracked expiry for a token issued at `issued_at`
/// with a server-reported `expires_in_secs` lifetime, pulled in by
/// `TOKEN_REFRESH_HEADROOM` so `token_valid` triggers a proactive refresh
/// before the real server-side expiry, not after. `expires_in_secs` is
/// first clamped to `MAX_TOKEN_LIFETIME` -- an unbounded value fed straight
/// into `Instant + Duration` (which panics on overflow) would let a single
/// malformed server response kill the polling thread. `saturating_sub`
/// avoids a (currently implausible, but not type-impossible) underflow
/// panic if a server ever reported an `expires_in` shorter than the
/// headroom itself.
fn compute_expiry(issued_at: Instant, expires_in_secs: u64) -> Instant {
    let lifetime = Duration::from_secs(expires_in_secs).min(MAX_TOKEN_LIFETIME);
    issued_at + lifetime.saturating_sub(TOKEN_REFRESH_HEADROOM)
}

/// Pure, clock-injectable validity check -- takes `now` explicitly rather
/// than reading `Instant::now()` internally, so this can be unit tested
/// deterministically without sleeping or mocking the clock. Only the actual
/// token-request HTTP call needs this codebase's established "can't
/// meaningfully unit test real I/O" carve-out (`adsb_exchange.rs`/
/// `geoclue.rs`'s own precedent) -- this decision logic does not.
fn token_valid(state: &TokenState, now: Instant) -> bool {
    now < state.expires_at
}

/// `AircraftProvider` implementation backed by OpenSky Network (Epic 5).
pub struct OpenSkySource {
    client: reqwest::Client,
    client_id: Option<String>,
    client_secret: Option<String>,
    /// Cached OAuth2 bearer token, if one has been successfully obtained.
    /// `fetch(&self, ...)` (the `AircraftProvider` trait signature) takes
    /// `&self`, not `&mut self`, so remembering a token across calls needs
    /// interior mutability -- same reasoning `adsb_exchange.rs`'s
    /// `clamp_warned: AtomicBool` already establishes for a simpler
    /// single-flag case; this needs a full `Mutex` since the cached state
    /// here is a token string + expiry, not one boolean.
    token: Mutex<Option<TokenState>>,
}

impl OpenSkySource {
    pub fn new() -> Self {
        let client_id = std::env::var(API_CLIENT_ENV_VAR).ok();
        let client_secret = std::env::var(API_SECRET_ENV_VAR).ok();
        if client_id.is_none() || client_secret.is_none() {
            // Logged once here at construction, not inside `fetch()` --
            // fetch() runs every `refresh_interval_s`, this shouldn't spam
            // (exact precedent: `AdsbExchangeSource::new()`).
            log::warn!(
                "{API_CLIENT_ENV_VAR} and/or {API_SECRET_ENV_VAR} are not set -- OpenSky fetches will be skipped until both are configured"
            );
        }
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .unwrap_or_else(|err| {
                // Same graceful-degradation precedent `adsb_exchange.rs`
                // already sets for this exact fallible path.
                log::warn!(
                    "Failed to build a reqwest client with a custom timeout ({err}); falling back to reqwest's default client"
                );
                reqwest::Client::new()
            });
        Self {
            client,
            client_id,
            client_secret,
            token: Mutex::new(None),
        }
    }

    #[cfg(test)]
    fn test_source(client_id: Option<&str>, client_secret: Option<&str>) -> Self {
        Self {
            client: reqwest::Client::new(),
            client_id: client_id.map(|s| s.to_string()),
            client_secret: client_secret.map(|s| s.to_string()),
            token: Mutex::new(None),
        }
    }

    #[cfg(test)]
    fn test_source_with_cached_token(access_token: &str, expires_at: Instant) -> Self {
        Self {
            client: reqwest::Client::new(),
            client_id: None,
            client_secret: None,
            token: Mutex::new(Some(TokenState {
                access_token: access_token.to_string(),
                expires_at,
            })),
        }
    }

    /// Returns a valid cached token, or authenticates for a fresh one if the
    /// cache is empty/expired. Returns `ProviderError::Unavailable`
    /// immediately, with no network call, if either credential is missing
    /// (AC #2).
    async fn get_valid_token(&self) -> Result<String, ProviderError> {
        let now = Instant::now();
        {
            let guard = self
                .token
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(state) = guard.as_ref()
                && token_valid(state, now)
            {
                return Ok(state.access_token.clone());
            }
        }

        let (Some(client_id), Some(client_secret)) = (&self.client_id, &self.client_secret) else {
            return Err(ProviderError::Unavailable);
        };

        let response = self
            .client
            .post(AUTH_URL)
            .form(&[
                ("grant_type", "client_credentials"),
                ("client_id", client_id.as_str()),
                ("client_secret", client_secret.as_str()),
            ])
            .send()
            .await
            .map_err(|err| {
                log::warn!("OpenSky OAuth2 token request failed: {err}");
                ProviderError::Unavailable
            })?;

        if let Some(err) = map_error_status(response.status()) {
            return Err(err);
        }

        let parsed: TokenResponse = response.json().await.map_err(|err| {
            log::warn!("Failed to parse OpenSky OAuth2 token response: {err}");
            ProviderError::MalformedResponse
        })?;

        let state = TokenState {
            access_token: parsed.access_token.clone(),
            expires_at: compute_expiry(now, parsed.expires_in),
        };
        *self
            .token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(state);

        Ok(parsed.access_token)
    }

    /// Clears the cached token, forcing the next `get_valid_token` call to
    /// re-authenticate rather than reuse a token the server has just
    /// rejected. Used by `fetch`'s single 401-triggered retry.
    fn invalidate_token(&self) {
        *self
            .token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    /// One `states/all` HTTP attempt with the given (already-valid-per-cache)
    /// token, returning the raw response for the caller to inspect the
    /// status of -- extracted out of `fetch` so a 401 can be detected and
    /// retried before `map_error_status` collapses it into the generic
    /// `Unavailable` the caller can't distinguish from a non-recoverable
    /// failure.
    async fn request_states(
        &self,
        token: &str,
        lamin: f64,
        lomin: f64,
        lamax: f64,
        lomax: f64,
    ) -> Result<reqwest::Response, ProviderError> {
        // Six decimal places -- sub-meter precision, matching the same
        // "far more than this query needs" reasoning `adsb_exchange.rs`
        // already documents for its own lat/lon URL formatting.
        self.client
            .get(STATES_URL)
            .query(&[
                ("lamin", format!("{lamin:.6}")),
                ("lomin", format!("{lomin:.6}")),
                ("lamax", format!("{lamax:.6}")),
                ("lomax", format!("{lomax:.6}")),
                ("extended", "1".to_string()),
            ])
            .bearer_auth(token)
            .send()
            .await
            .map_err(|err| {
                log::warn!("OpenSky states request failed: {err}");
                ProviderError::Unavailable
            })
    }
}

impl Default for OpenSkySource {
    fn default() -> Self {
        Self::new()
    }
}

impl AircraftProvider for OpenSkySource {
    fn name(&self) -> &'static str {
        "opensky"
    }

    async fn fetch(
        &self,
        latitude: f64,
        longitude: f64,
        radius_km: f64,
    ) -> Result<Vec<NormalizedAircraft>, ProviderError> {
        let (lamin, lomin, lamax, lomax) = domain::bounding_box_km(latitude, longitude, radius_km);

        let token = self.get_valid_token().await?;
        let mut response = self
            .request_states(&token, lamin, lomin, lamax, lomax)
            .await?;

        // A 401 on a request built from what `get_valid_token` believed was
        // a still-valid cached token is a legitimate (if rare) race against
        // the token's real server-side expiry (clock drift, early
        // revocation) -- invalidate the cache and retry exactly once with a
        // freshly authenticated token, rather than surfacing it as a hard
        // failure and leaving every fetch until the token's local
        // (headroom-adjusted) expiry lapses.
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            self.invalidate_token();
            let fresh_token = self.get_valid_token().await?;
            response = self
                .request_states(&fresh_token, lamin, lomin, lamax, lomax)
                .await?;
        }

        if let Some(err) = map_error_status(response.status()) {
            return Err(err);
        }

        let parsed: StatesResponse = response.json().await.map_err(|err| {
            log::warn!("Failed to parse OpenSky states response: {err}");
            ProviderError::MalformedResponse
        })?;

        let now = Utc::now();
        Ok(parsed
            .states
            .unwrap_or_default()
            .into_iter()
            .filter_map(|raw| normalize(raw, now))
            .collect())
    }
}

/// Maps a response status to the error the caller should short-circuit on,
/// or `None` for a status this adapter should proceed to parse the body of.
/// Exactly mirrors `adsb_exchange.rs::map_error_status` -- a pure, directly
/// testable function so a status-code typo or inverted condition can't
/// silently break either the auth or the states request path (both call
/// this same function).
fn map_error_status(status: reqwest::StatusCode) -> Option<ProviderError> {
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        Some(ProviderError::RateLimited)
    } else if !status.is_success() {
        Some(ProviderError::Unavailable)
    } else {
        None
    }
}

/// `{ "time": ..., "states": [...] }` -- `states` is nullable (OpenSky
/// returns `null` rather than `[]` when nothing is in view for the query).
#[derive(Debug, serde::Deserialize)]
struct StatesResponse {
    #[allow(dead_code)] // not needed by this story; kept for schema fidelity
    time: i64,
    states: Option<Vec<RawStateVector>>,
}

/// One OpenSky state vector -- a positional JSON array of 18 elements, not
/// a JSON object, so this is a tuple struct (serde deserializes a JSON
/// array into a tuple/tuple-struct by position) rather than a
/// `#[derive(Deserialize)]` struct with named fields like
/// `adsb_exchange.rs`'s `RawAircraft`. Field order per OpenSky's REST API
/// docs, verified during this story's creation:
#[derive(Debug, serde::Deserialize)]
struct RawStateVector(
    String,                    // 0: icao24
    Option<String>,            // 1: callsign
    String,                    // 2: origin_country
    Option<i64>,               // 3: time_position
    i64,                       // 4: last_contact
    Option<f64>,               // 5: longitude
    Option<f64>,               // 6: latitude
    Option<f64>,               // 7: baro_altitude (meters)
    bool,                      // 8: on_ground
    Option<f64>,               // 9: velocity (m/s)
    Option<f64>,               // 10: true_track (degrees)
    Option<f64>,               // 11: vertical_rate (m/s)
    Option<serde_json::Value>, // 12: sensors
    Option<f64>,               // 13: geo_altitude (meters)
    Option<String>,            // 14: squawk
    bool,                      // 15: spi
    Option<i64>,               // 16: position_source
    Option<i64>,               // 17: category
);

/// A record missing its identity (`icao24`, non-optional per the schema and
/// so never actually absent in practice) or position (`latitude`/
/// `longitude`, genuinely nullable) is dropped rather than surfacing a
/// malformed-response error for the whole batch -- one bad record in an
/// otherwise-good response shouldn't discard every other aircraft in it
/// (exact precedent: `adsb_exchange.rs::normalize`).
fn normalize(raw: RawStateVector, now: DateTime<Utc>) -> Option<NormalizedAircraft> {
    let RawStateVector(
        icao24,
        callsign,
        _origin_country,
        time_position,
        last_contact,
        longitude,
        latitude,
        baro_altitude,
        on_ground,
        velocity,
        true_track,
        vertical_rate,
        _sensors,
        geo_altitude,
        squawk,
        _spi,
        _position_source,
        category,
    ) = raw;

    // `icao24` is non-optional per the schema and never actually empty in
    // practice, but a defensive guard costs nothing and matches this
    // codebase's "drop a record missing its identity" precedent -- an
    // empty string would otherwise flow through to the cache's `icao_hex`
    // `PRIMARY KEY`.
    if icao24.is_empty() {
        return None;
    }
    let latitude = latitude?;
    let longitude = longitude?;

    // OpenSky space-pads `callsign` the same way ADS-B Exchange pads
    // `flight` -- identical treatment to `adsb_exchange.rs`'s existing
    // trim + empty-filter.
    let callsign = callsign
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    // On the ground with no reported barometric altitude has a
    // well-defined altitude (0 ft) -- mirrors `adsb_exchange.rs`'s
    // `"ground" => Some(0.0)` treatment for the analogous ADS-B Exchange
    // case. Otherwise prefer `baro_altitude`, falling back to
    // `geo_altitude` if absent (same "prefer primary, fall back to
    // secondary" pattern `adsb_exchange.rs` uses for
    // `baro_rate.or(geom_rate)`).
    let altitude_ft = if on_ground && baro_altitude.is_none() {
        Some(0.0)
    } else {
        baro_altitude.or(geo_altitude).map(domain::m_to_ft)
    };

    let ground_speed_kt = velocity.map(domain::mps_to_kt);
    let vertical_speed_fpm = vertical_rate.map(domain::mps_to_fpm);

    // OpenSky's `category` is an integer code, not a string like ADS-B
    // Exchange's `"A3"` -- `0` means "no information", treated the same as
    // `None` rather than the misleading `Some("0")`. No category-code
    // lookup table exists in this codebase; the numeric string is a
    // disclosed, deliberately minimal choice for this story's scope.
    let category = category.filter(|&c| c != 0).map(|c| c.to_string());

    // Both `time_position`/`last_contact` are Unix timestamps (seconds),
    // not a "seconds ago" delta like ADS-B Exchange's `seen` field.
    // `time_position` is the freshest position-specific timestamp when
    // present; `last_contact` (always present per the schema) is the
    // fallback. A timestamp that fails to convert, lands implausibly far in
    // the future (clock skew between OpenSky's server and this machine), or
    // implausibly far in the past (a live `states/all` response reporting
    // something not actually recent -- a data-quality issue, not a normal
    // case), falls back to `now` -- same defensive-clamp spirit as
    // `adsb_exchange.rs`'s `seen`-based guard, adapted for this provider's
    // absolute (not relative) timestamp shape. 24 hours reuses this
    // codebase's own established staleness ceiling (`app::
    // MAX_CACHE_FALLBACK_AGE_SECONDS`), not a new arbitrary threshold.
    let data_timestamp = time_position
        .or(Some(last_contact))
        .and_then(|ts| DateTime::from_timestamp(ts, 0))
        .filter(|dt| {
            *dt <= now + chrono::Duration::seconds(60) && *dt >= now - chrono::Duration::hours(24)
        })
        .unwrap_or(now);

    Some(NormalizedAircraft {
        icao_hex: icao24,
        callsign,
        // OpenSky's `states/all` endpoint carries none of these fields --
        // a scope boundary, not an oversight, matching the exact precedent
        // `adsb_exchange.rs`'s own Story 1.3 scope boundary already set.
        registration: None,
        aircraft_type: None,
        manufacturer: None,
        operator: None,
        origin: None,
        destination: None,
        airline: None,
        latitude,
        longitude,
        altitude_ft,
        ground_speed_kt,
        vertical_speed_fpm,
        heading_deg: true_track,
        squawk,
        category,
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

    #[test]
    fn name_is_opensky() {
        assert_eq!(OpenSkySource::new().name(), "opensky");
    }

    #[test]
    fn fetch_with_no_credentials_returns_unavailable_without_any_network_call() {
        let source = OpenSkySource::test_source(None, None);
        let result = block_on(source.fetch(0.0, 0.0, 50.0));
        assert!(matches!(result, Err(ProviderError::Unavailable)));
    }

    #[test]
    fn fetch_with_missing_client_id_returns_unavailable() {
        let source = OpenSkySource::test_source(None, Some("secret"));
        let result = block_on(source.fetch(0.0, 0.0, 50.0));
        assert!(matches!(result, Err(ProviderError::Unavailable)));
    }

    #[test]
    fn fetch_with_missing_client_secret_returns_unavailable() {
        let source = OpenSkySource::test_source(Some("client"), None);
        let result = block_on(source.fetch(0.0, 0.0, 50.0));
        assert!(matches!(result, Err(ProviderError::Unavailable)));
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

    #[test]
    fn token_valid_well_before_expiry_is_true() {
        let now = Instant::now();
        let state = TokenState {
            access_token: "x".to_string(),
            expires_at: now + Duration::from_secs(600),
        };
        assert!(token_valid(&state, now));
    }

    #[test]
    fn token_valid_past_expiry_is_false() {
        let now = Instant::now();
        let expires_at = now.checked_sub(Duration::from_secs(1)).unwrap_or(now);
        let state = TokenState {
            access_token: "x".to_string(),
            expires_at,
        };
        assert!(!token_valid(&state, now));
    }

    #[test]
    fn token_valid_exactly_at_expiry_is_false() {
        let now = Instant::now();
        let state = TokenState {
            access_token: "x".to_string(),
            expires_at: now,
        };
        assert!(!token_valid(&state, now));
    }

    #[test]
    fn compute_expiry_subtracts_the_refresh_headroom_from_expires_in() {
        let issued_at = Instant::now();
        let expiry = compute_expiry(issued_at, 1800); // 30 min, OpenSky's documented default
        assert_eq!(expiry, issued_at + Duration::from_secs(1800 - 30));
    }

    #[test]
    fn compute_expiry_does_not_underflow_when_expires_in_is_shorter_than_headroom() {
        let issued_at = Instant::now();
        let expiry = compute_expiry(issued_at, 10); // shorter than the 30s headroom
        assert_eq!(expiry, issued_at); // saturates to zero remaining lifetime, not a panic
    }

    #[test]
    fn compute_expiry_clamps_an_absurdly_large_expires_in_instead_of_overflowing() {
        let issued_at = Instant::now();
        // A malformed/buggy server response reporting a near-u64::MAX
        // lifetime must not panic via `Instant + Duration` overflow.
        let expiry = compute_expiry(issued_at, u64::MAX);
        assert_eq!(
            expiry,
            issued_at + MAX_TOKEN_LIFETIME.saturating_sub(TOKEN_REFRESH_HEADROOM)
        );
    }

    #[test]
    fn invalidate_token_clears_the_cached_token() {
        let source = OpenSkySource::test_source_with_cached_token(
            "cached",
            Instant::now() + Duration::from_secs(600),
        );
        source.invalidate_token();
        let guard = source.token.lock().unwrap_or_else(|p| p.into_inner());
        assert!(guard.is_none());
    }

    #[test]
    fn get_valid_token_reuses_a_still_valid_cached_token_without_reauthenticating() {
        let source = OpenSkySource::test_source_with_cached_token(
            "cached",
            Instant::now() + Duration::from_secs(600),
        );
        let token = block_on(source.get_valid_token()).expect("cached token should be reused");
        assert_eq!(token, "cached");
    }

    #[test]
    fn token_becomes_invalid_within_the_proactive_refresh_headroom_window() {
        // A token issued with a 1800s (30 min) server-reported lifetime,
        // checked at T+1780s -- 20s before the *real* server-side expiry,
        // but past the locally-adjusted (headroom-reduced) expiry this
        // adapter tracks. Proves the proactive-refresh design actually
        // refreshes early rather than only on a live 401.
        let issued_at = Instant::now();
        let state = TokenState {
            access_token: "x".to_string(),
            expires_at: compute_expiry(issued_at, 1800),
        };
        let checked_at = issued_at + Duration::from_secs(1780);
        assert!(!token_valid(&state, checked_at));
    }

    fn sample_states_response() -> &'static str {
        r#"{
            "time": 1700000000,
            "states": [
                ["a1b2c3", "UAL123  ", "United States", 1699999990, 1699999995, -104.9903, 39.7392, 10668.0, false, 231.6, 270.0, -0.5, null, 10800.0, "1200", false, 0, 3],
                ["d4e5f6", "N54321  ", "United States", null, 1699999998, -105.0, 39.8, null, true, null, null, null, null, null, null, false, 0, null],
                ["missing-position", null, "United States", 1699999990, 1699999995, null, null, null, false, null, null, null, null, null, null, false, 0, null]
            ]
        }"#
    }

    #[test]
    fn realistic_multi_aircraft_response_parses() {
        let parsed: StatesResponse =
            serde_json::from_str(sample_states_response()).expect("sample response should parse");
        let states = parsed.states.expect("states should be Some");
        assert_eq!(states.len(), 3);
        assert_eq!(states[0].0, "a1b2c3");
    }

    #[test]
    fn normalize_maps_a_full_airborne_record() {
        let parsed: StatesResponse = serde_json::from_str(sample_states_response()).unwrap();
        let states = parsed.states.unwrap();
        let now = Utc::now();
        let aircraft = normalize(states.into_iter().next().unwrap(), now)
            .expect("full record should normalize");

        assert_eq!(aircraft.icao_hex, "a1b2c3");
        assert_eq!(aircraft.callsign, Some("UAL123".to_string()));
        assert!((aircraft.altitude_ft.unwrap() - domain::m_to_ft(10668.0)).abs() < 1e-6);
        assert!((aircraft.ground_speed_kt.unwrap() - domain::mps_to_kt(231.6)).abs() < 1e-6);
        assert!((aircraft.vertical_speed_fpm.unwrap() - domain::mps_to_fpm(-0.5)).abs() < 1e-6);
        assert_eq!(aircraft.heading_deg, Some(270.0));
        assert_eq!(aircraft.squawk, Some("1200".to_string()));
        assert_eq!(aircraft.category, Some("3".to_string()));
        // Scope-boundary fields (states/all carries none of these).
        assert_eq!(aircraft.registration, None);
        assert_eq!(aircraft.aircraft_type, None);
        assert_eq!(aircraft.manufacturer, None);
        assert_eq!(aircraft.operator, None);
        assert_eq!(aircraft.origin, None);
        assert_eq!(aircraft.destination, None);
        assert_eq!(aircraft.airline, None);
    }

    #[test]
    fn normalize_maps_on_ground_with_null_baro_altitude_to_zero_feet() {
        let parsed: StatesResponse = serde_json::from_str(sample_states_response()).unwrap();
        let states = parsed.states.unwrap();
        let now = Utc::now();
        let aircraft = normalize(states.into_iter().nth(1).unwrap(), now)
            .expect("on-ground record should normalize");
        assert_eq!(aircraft.altitude_ft, Some(0.0));
        assert_eq!(aircraft.ground_speed_kt, None);
        assert_eq!(aircraft.category, None, "category 0/null maps to None");
    }

    #[test]
    fn normalize_drops_a_record_with_an_empty_icao24() {
        let raw = RawStateVector(
            String::new(),
            None,
            "United States".to_string(),
            None,
            1_700_000_000,
            Some(2.0),
            Some(1.0),
            None,
            false,
            None,
            None,
            None,
            None,
            None,
            None,
            false,
            None,
            None,
        );
        let now = Utc::now();
        assert!(normalize(raw, now).is_none());
    }

    #[test]
    fn normalize_drops_a_record_missing_position() {
        let parsed: StatesResponse = serde_json::from_str(sample_states_response()).unwrap();
        let states = parsed.states.unwrap();
        let now = Utc::now();
        let aircraft = normalize(states.into_iter().nth(2).unwrap(), now);
        assert!(aircraft.is_none());
    }

    #[test]
    fn full_batch_normalization_drops_only_the_bad_record() {
        let parsed: StatesResponse = serde_json::from_str(sample_states_response()).unwrap();
        let states = parsed.states.unwrap();
        let now = Utc::now();
        let aircraft: Vec<_> = states
            .into_iter()
            .filter_map(|raw| normalize(raw, now))
            .collect();
        assert_eq!(aircraft.len(), 2);
    }

    #[test]
    fn normalize_falls_back_to_geo_altitude_when_baro_altitude_missing_and_not_on_ground() {
        let raw = RawStateVector(
            "abc123".to_string(),
            None,
            "United States".to_string(),
            None,
            1699999995,
            Some(2.0),
            Some(1.0),
            None,  // baro_altitude missing
            false, // not on ground
            None,
            None,
            None,
            None,
            Some(1000.0), // geo_altitude present
            None,
            false,
            None,
            None,
        );
        let now = Utc::now();
        let aircraft = normalize(raw, now).expect("valid position should normalize");
        assert!((aircraft.altitude_ft.unwrap() - domain::m_to_ft(1000.0)).abs() < 1e-6);
    }

    #[test]
    fn normalize_uses_time_position_when_present() {
        let raw = RawStateVector(
            "abc123".to_string(),
            None,
            "United States".to_string(),
            Some(1_700_000_100),
            1_700_000_000,
            Some(2.0),
            Some(1.0),
            None,
            false,
            None,
            None,
            None,
            None,
            None,
            None,
            false,
            None,
            None,
        );
        let now = DateTime::from_timestamp(1_700_000_200, 0).unwrap();
        let aircraft = normalize(raw, now).expect("valid position should normalize");
        assert_eq!(
            aircraft.data_timestamp,
            DateTime::from_timestamp(1_700_000_100, 0).unwrap()
        );
    }

    #[test]
    fn normalize_falls_back_to_last_contact_when_time_position_missing() {
        let raw = RawStateVector(
            "abc123".to_string(),
            None,
            "United States".to_string(),
            None,
            1_700_000_050,
            Some(2.0),
            Some(1.0),
            None,
            false,
            None,
            None,
            None,
            None,
            None,
            None,
            false,
            None,
            None,
        );
        let now = DateTime::from_timestamp(1_700_000_200, 0).unwrap();
        let aircraft = normalize(raw, now).expect("valid position should normalize");
        assert_eq!(
            aircraft.data_timestamp,
            DateTime::from_timestamp(1_700_000_050, 0).unwrap()
        );
    }

    #[test]
    fn normalize_implausible_future_timestamp_falls_back_to_now() {
        let now = Utc::now();
        let far_future_ts = (now + chrono::Duration::seconds(3600)).timestamp();
        let raw = RawStateVector(
            "abc123".to_string(),
            None,
            "United States".to_string(),
            None,
            far_future_ts,
            Some(2.0),
            Some(1.0),
            None,
            false,
            None,
            None,
            None,
            None,
            None,
            None,
            false,
            None,
            None,
        );
        let aircraft = normalize(raw, now).expect("valid position should normalize");
        assert_eq!(aircraft.data_timestamp, now);
    }

    #[test]
    fn normalize_implausibly_old_timestamp_falls_back_to_now() {
        let now = Utc::now();
        let implausibly_old_ts = (now - chrono::Duration::hours(25)).timestamp();
        let raw = RawStateVector(
            "abc123".to_string(),
            None,
            "United States".to_string(),
            None,
            implausibly_old_ts,
            Some(2.0),
            Some(1.0),
            None,
            false,
            None,
            None,
            None,
            None,
            None,
            None,
            false,
            None,
            None,
        );
        let aircraft = normalize(raw, now).expect("valid position should normalize");
        assert_eq!(aircraft.data_timestamp, now);
    }

    #[test]
    fn normalize_trims_padded_callsign() {
        let raw = RawStateVector(
            "abc123".to_string(),
            Some("N54321  ".to_string()),
            "United States".to_string(),
            None,
            1_700_000_000,
            Some(2.0),
            Some(1.0),
            None,
            false,
            None,
            None,
            None,
            None,
            None,
            None,
            false,
            None,
            None,
        );
        let now = Utc::now();
        let aircraft = normalize(raw, now).expect("valid position should normalize");
        assert_eq!(aircraft.callsign, Some("N54321".to_string()));
    }

    #[test]
    fn normalize_empty_callsign_after_trim_is_none() {
        let raw = RawStateVector(
            "abc123".to_string(),
            Some("        ".to_string()),
            "United States".to_string(),
            None,
            1_700_000_000,
            Some(2.0),
            Some(1.0),
            None,
            false,
            None,
            None,
            None,
            None,
            None,
            None,
            false,
            None,
            None,
        );
        let now = Utc::now();
        let aircraft = normalize(raw, now).expect("valid position should normalize");
        assert_eq!(aircraft.callsign, None);
    }
}
