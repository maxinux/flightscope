//! Pure domain logic: `NormalizedAircraft`, `Prediction`, `VisibilityScore`.
//!
//! Zero I/O, zero knowledge of any specific provider, UI toolkit, or storage engine
//! (architecture AD-1). `NormalizedAircraft` is populated starting in Story 1.3
//! (the epics.md AC for that story explicitly says it normalizes provider
//! responses into `NormalizedAircraft` -- this comment previously and
//! incorrectly attributed it to Story 1.4, which only adds `VisibilityScore`).
//!
//! `predict` (Story 3.1) is a free function, not a `PredictionEngine::predict`
//! associated function -- the architecture spine's prose names both
//! `PredictionEngine` and `VisibilityScore` as if they were types, but every
//! domain computation actually shipped so far (`distance_km`, `bearing_deg`,
//! `elevation_deg`, `eta_overhead_minutes`, `visibility_score`) is a free
//! function, unflagged as a deviation across three prior code reviews.
//! `predict` continues that same established convention.
//!
//! `domain/` must never depend on `ports/` -- `ports/mod.rs` already depends
//! on `NormalizedAircraft` (Story 1.3), so the dependency arrow points
//! ports -> domain. Functions here take plain `f64` observer coordinates,
//! not `ports::Location`, to avoid reversing that arrow (architecture AD-1).

const EARTH_RADIUS_KM: f64 = 6371.0;

/// A provider-agnostic aircraft record (architecture AD-3: nothing outside
/// `adapters/providers/*` should ever need a provider-specific shape).
///
/// **Scope boundary (Story 1.3):** `manufacturer`, `operator`, `origin`,
/// `destination`, and `airline` are always `None` for now -- ADS-B
/// Exchange's live position feed doesn't carry them (they need a separate
/// registry/route lookup this story doesn't build). Don't fabricate
/// placeholder values for these; a later story adds the enrichment source
/// Story 1.5's Detail Pane actually needs them for.
#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedAircraft {
    /// ICAO Hex identifier -- this record's identity.
    pub icao_hex: String,
    pub callsign: Option<String>,
    pub registration: Option<String>,
    pub aircraft_type: Option<String>,
    pub manufacturer: Option<String>,
    pub operator: Option<String>,
    pub origin: Option<String>,
    pub destination: Option<String>,
    pub airline: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    pub altitude_ft: Option<f64>,
    pub ground_speed_kt: Option<f64>,
    pub vertical_speed_fpm: Option<f64>,
    pub heading_deg: Option<f64>,
    pub squawk: Option<String>,
    pub category: Option<String>,
    pub data_timestamp: chrono::DateTime<chrono::Utc>,
}

/// Great-circle distance between the observer and a point, in kilometers
/// (haversine formula). Hand-rolled rather than pulling in a `geo`/
/// `haversine` crate -- this project's "don't add a dependency before you
/// need it" discipline, and the formula is small/well-known enough not to
/// need one.
pub fn distance_km(observer_lat: f64, observer_lon: f64, point_lat: f64, point_lon: f64) -> f64 {
    let lat1 = observer_lat.to_radians();
    let lat2 = point_lat.to_radians();
    let dlat = (point_lat - observer_lat).to_radians();
    let dlon = (point_lon - observer_lon).to_radians();

    let a = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    // Floating-point rounding can push `a` fractionally past 1.0 for
    // near-antipodal coordinates, which would send an out-of-domain value
    // into `.asin()` (producing NaN) -- clamp to `asin`'s valid input range.
    let c = 2.0 * a.clamp(0.0, 1.0).sqrt().asin();
    EARTH_RADIUS_KM * c
}

/// Initial bearing (forward azimuth) from the observer to a point, in
/// degrees, normalized to `[0, 360)`. 0 = due north, 90 = due east.
pub fn bearing_deg(observer_lat: f64, observer_lon: f64, point_lat: f64, point_lon: f64) -> f64 {
    let lat1 = observer_lat.to_radians();
    let lat2 = point_lat.to_radians();
    let dlon = (point_lon - observer_lon).to_radians();

    let y = dlon.sin() * lat2.cos();
    let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlon.cos();
    let theta_deg = y.atan2(x).to_degrees();
    (theta_deg + 360.0) % 360.0
}

/// Maps a bearing to its nearest 8-point compass abbreviation, for row
/// display (e.g. `"NW 318°"`, matching the Main List mockup's plain-text
/// style -- no dedicated bearing-indicator DESIGN.md component exists).
pub fn compass_abbreviation(bearing_deg: f64) -> &'static str {
    const DIRECTIONS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    DIRECTIONS[compass_index(bearing_deg)]
}

/// Nearest 8-point compass index (`0` = N, `1` = NE, ... `7` = NW) for a
/// bearing -- shared by `compass_abbreviation` and `compass_direction_name`
/// so the two labelings can't drift out of sync.
fn compass_index(bearing_deg: f64) -> usize {
    let normalized = bearing_deg.rem_euclid(360.0);
    ((normalized + 22.5) / 45.0) as usize % 8
}

/// Maps a bearing to its full-word 8-point compass name (e.g. `"Northwest"`),
/// for Direction Assistance's plain-language phrasing (FR-12: "Look
/// Northwest, 38°, Elevation 29°") -- a sibling to `compass_abbreviation`,
/// not a replacement; Main List rows and Aircraft Detail's Bearing field
/// keep using the abbreviated form.
pub fn compass_direction_name(bearing_deg: f64) -> &'static str {
    const DIRECTIONS: [&str; 8] = [
        "North",
        "Northeast",
        "East",
        "Southeast",
        "South",
        "Southwest",
        "West",
        "Northwest",
    ];
    DIRECTIONS[compass_index(bearing_deg)]
}

/// The vertical look-angle from the observer to an aircraft, in degrees
/// (FR-12's "Elevation 29°"). `atan2(vertical_diff_m, horizontal_distance_m)`
/// is the exact elevation-angle formula for a local horizontal coordinate
/// system -- not an approximation -- and safely handles `distance_km == 0.0`
/// (directly overhead) without a special-case guard, returning ±90°.
///
/// `None` if `aircraft_altitude_ft` is missing -- no vertical angle can be
/// computed without it. `observer_altitude_m` defaults to `0.0` (sea level)
/// when `None`, matching `Config.observer_altitude_m`'s own default (most
/// users won't configure this).
///
/// The result is **not clamped** -- a negative elevation (aircraft below the
/// observer's own altitude) is physically valid, not an error case.
pub fn elevation_deg(
    observer_altitude_m: Option<f64>,
    aircraft_altitude_ft: Option<f64>,
    distance_km: f64,
) -> Option<f64> {
    let aircraft_altitude_ft = aircraft_altitude_ft?;
    let observer_altitude_m = observer_altitude_m.unwrap_or(0.0);

    // TOML v1.0 allows `nan`/`inf` as valid float literals, so a malformed
    // `observer_altitude_m` in the user's config file can reach here as a
    // real NaN/infinity, not just a theoretical concern.
    if !aircraft_altitude_ft.is_finite()
        || !observer_altitude_m.is_finite()
        || !distance_km.is_finite()
    {
        return None;
    }

    let aircraft_altitude_m = aircraft_altitude_ft * 0.3048;
    let vertical_diff_m = aircraft_altitude_m - observer_altitude_m;
    let horizontal_distance_m = distance_km * 1000.0;

    Some(vertical_diff_m.atan2(horizontal_distance_m).to_degrees())
}

/// How much to trust a `Prediction`'s projected position, per FR-10's exact
/// thresholds (based on how stale the fix it was projected from is).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PredictionConfidence {
    High,
    Medium,
    Low,
}

/// An estimated *current* position for an aircraft whose last fix has gone
/// stale, projected from its last known speed, heading, and timestamp
/// (FR-9). The architecture spine's own AD-4 prose describes a richer
/// eventual shape (predicted position, bearing, elevation, ETA, confidence)
/// -- this story's `Prediction` deliberately carries only position and
/// confidence; see `predict`'s own doc comment for why bearing/elevation/ETA
/// aren't included yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Prediction {
    pub predicted_latitude: f64,
    pub predicted_longitude: f64,
    pub confidence: PredictionConfidence,
}

/// Projects an aircraft's estimated *current* position from its last known
/// ground speed, heading, and fix timestamp (FR-9, addendum.md's own
/// "Future Position = speed × delay, projected along heading").
///
/// `None` if `ground_speed_kt` or `heading_deg` is missing -- no projection
/// is possible without both. Unlike `eta_overhead_minutes`, a ground speed
/// of exactly `0.0` is **valid**, not a `None` case: a stationary/parked
/// aircraft has a perfectly well-defined predicted position (its own
/// unchanged one); only a *negative* speed is nonsensical.
///
/// Deliberately does **not** take observer coordinates, unlike
/// `bearing_deg`/`elevation_deg`/`eta_overhead_minutes` -- those are all
/// observer-relative values this function's own `Prediction` doesn't carry
/// (see `Prediction`'s doc comment). Callers that need Direction Assistance
/// to reflect the predicted position get that by substituting
/// `predicted_latitude`/`predicted_longitude` into their own existing
/// `bearing_deg`/`distance_km` calls, not from anything computed here.
pub fn predict(aircraft: &NormalizedAircraft) -> Option<Prediction> {
    let ground_speed_kt = aircraft.ground_speed_kt?;
    let heading_deg = aircraft.heading_deg?;
    if !ground_speed_kt.is_finite()
        || !heading_deg.is_finite()
        || !aircraft.latitude.is_finite()
        || !aircraft.longitude.is_finite()
        || ground_speed_kt < 0.0
    {
        return None;
    }

    let data_age_s = data_age_seconds(aircraft);
    // 1 knot = 1.852 km/h (same conversion factor `eta_overhead_minutes`
    // already uses); data_age_s / 3600.0 converts elapsed seconds to hours
    // so `speed (km/h) * delay (h) = distance traveled (km)`.
    let distance_traveled_km = ground_speed_kt * 1.852 * (data_age_s / 3600.0);

    let (predicted_latitude, predicted_longitude) = project_position(
        aircraft.latitude,
        aircraft.longitude,
        heading_deg,
        distance_traveled_km,
    );

    Some(Prediction {
        predicted_latitude,
        predicted_longitude,
        confidence: prediction_confidence(data_age_s),
    })
}

/// The great-circle "destination point given distance and bearing" formula
/// -- the natural counterpart to `distance_km`/`bearing_deg`'s own
/// hand-rolled haversine/initial-bearing formulas, using the same
/// `EARTH_RADIUS_KM` constant.
fn project_position(lat_deg: f64, lon_deg: f64, bearing_deg: f64, distance_km: f64) -> (f64, f64) {
    let lat1 = lat_deg.to_radians();
    let lon1 = lon_deg.to_radians();
    let bearing = bearing_deg.to_radians();
    let angular_distance = distance_km / EARTH_RADIUS_KM;

    // Floating-point rounding can push this fractionally out of `asin`'s
    // valid domain -- the exact same guard `distance_km` already applies
    // before its own `.asin()` call, for the identical reason.
    let sin_lat2 = (lat1.sin() * angular_distance.cos()
        + lat1.cos() * angular_distance.sin() * bearing.cos())
    .clamp(-1.0, 1.0);
    let lat2 = sin_lat2.asin();
    let lon2 = lon1
        + (bearing.sin() * angular_distance.sin() * lat1.cos())
            .atan2(angular_distance.cos() - lat1.sin() * lat2.sin());

    // Normalize to the canonical [-180, 180] range -- `distance_km`/
    // `bearing_deg` are exactly invariant to this (both consume longitude
    // only through periodic sin/cos), but `Prediction.predicted_longitude`
    // is a public field a future consumer could read directly.
    let lon2_deg = (lon2.to_degrees() + 180.0).rem_euclid(360.0) - 180.0;

    (lat2.to_degrees(), lon2_deg)
}

/// FR-10's exact Prediction Confidence thresholds.
fn prediction_confidence(data_age_seconds: f64) -> PredictionConfidence {
    if data_age_seconds < 60.0 {
        PredictionConfidence::High
    } else if data_age_seconds <= 180.0 {
        PredictionConfidence::Medium
    } else {
        PredictionConfidence::Low
    }
}

/// Formats an origin/destination pair as `"{origin} → {destination}"`, or
/// `"—"` if either is missing -- shared by the Main List row and the Detail
/// panel so the two surfaces can't drift out of sync on this formatting.
pub fn format_route(origin: Option<&str>, destination: Option<&str>) -> String {
    match (origin, destination) {
        (Some(origin), Some(destination)) => format!("{origin} → {destination}"),
        _ => "—".to_string(),
    }
}

/// Ranks how likely a spotter is to actually see and identify this aircraft
/// -- the sole sort key for the Main List (FR2), not raw distance.
///
/// **No formula is specified anywhere in the PRD, addendum, or architecture
/// spine** -- all three explicitly defer the exact weighting to
/// implementation (PRD FR-2's own `[ASSUMPTION]`: "tunable constants set by
/// the developer, not user-configurable in v1"). This is that first pass.
///
/// The epic names 6 inputs (distance, altitude, bearing,
/// heading-toward-observer, brightness estimate, Data Age), which collapse
/// to 4 independently-weighted subscores here: `bearing` is used internally
/// to derive `heading-toward-observer` (is the aircraft heading toward or
/// away from the observer?) rather than standing alone, and `brightness
/// estimate` is approximated from altitude alone since `NormalizedAircraft`
/// carries no photometric/sun-position data (the addendum itself frames
/// brightness+heading as line-of-sight proxies, not literal terrain
/// modeling). Weights sum to 1.0; higher score = more visible/preferred.
pub fn visibility_score(
    aircraft: &NormalizedAircraft,
    observer_latitude: f64,
    observer_longitude: f64,
    detection_radius_km: f64,
) -> f64 {
    // Dominant factor, matches the epic's own worked example (20,000 ft
    // outranks 900 ft): None (on-ground/unknown) gets a low-but-nonzero
    // default rather than the worst possible score. Clamped on both ends --
    // a present-but-negative `altitude_ft` (plausible noisy raw ADS-B data)
    // must not score worse than the missing-data default.
    let altitude_score = aircraft
        .altitude_ft
        .map(|ft| (ft / 40_000.0).clamp(0.0, 1.0))
        .unwrap_or(0.3);

    let distance = distance_km(
        observer_latitude,
        observer_longitude,
        aircraft.latitude,
        aircraft.longitude,
    );
    // Normalized to the user's own configured radius, not a magic absolute
    // constant, so it stays scale-appropriate whatever radius they've set.
    let distance_score = 1.0 - (distance / detection_radius_km).min(1.0);

    let bearing_to_aircraft = bearing_deg(
        observer_latitude,
        observer_longitude,
        aircraft.latitude,
        aircraft.longitude,
    );
    let bearing_from_aircraft_to_observer = (bearing_to_aircraft + 180.0) % 360.0;
    let approaching_score = aircraft
        .heading_deg
        .map(|heading| {
            let angular_diff = angular_difference(heading, bearing_from_aircraft_to_observer);
            1.0 - (angular_diff / 180.0)
        })
        .unwrap_or(0.5);

    let data_age_s = chrono::Utc::now()
        .signed_duration_since(aircraft.data_timestamp)
        .num_milliseconds() as f64
        / 1000.0;
    // Clamped on both ends -- a `data_timestamp` slightly ahead of the local
    // clock (plausible clock skew, not exotic) would otherwise push
    // `data_age_s` negative and the score above 1.0, breaking this
    // function's documented "weights sum to 1.0" invariant.
    let freshness_score = (1.0 - data_age_s / 60.0).clamp(0.0, 1.0);

    0.35 * altitude_score
        + 0.20 * distance_score
        + 0.20 * approaching_score
        + 0.25 * freshness_score
}

/// The absolute angular difference between two bearings, in `[0, 180]`.
fn angular_difference(a_deg: f64, b_deg: f64) -> f64 {
    let diff = (a_deg - b_deg).rem_euclid(360.0);
    diff.min(360.0 - diff)
}

/// Estimated minutes until this aircraft is directly overhead the observer.
///
/// **No formula for this is specified anywhere in the PRD, addendum, or
/// architecture spine** -- FR-3 names "ETA overhead" as a required field but
/// nothing downstream ever defines how to compute it. This is a first-pass
/// geometric estimate: distance divided by the aircraft's closing-speed
/// component along its heading toward the observer. Deliberately **not**
/// the same thing as architecture AD-4's future `PredictionEngine`/
/// `Prediction.eta` (Story 3.1) -- that projects a *stale* aircraft's
/// *current* position from a delayed fix; this estimates arrival time from
/// a *fresh* fix's present course and speed, a different problem.
///
/// Returns `None` if `ground_speed_kt` or `heading_deg` is missing (no
/// closing speed can be computed), or if the aircraft isn't actually
/// closing on the observer (heading away or tangential) -- a level pass or
/// receding aircraft has no meaningful "time until overhead," not a
/// negative or infinite one.
pub fn eta_overhead_minutes(
    aircraft: &NormalizedAircraft,
    observer_latitude: f64,
    observer_longitude: f64,
) -> Option<f64> {
    let ground_speed_kt = aircraft.ground_speed_kt?;
    let heading_deg = aircraft.heading_deg?;
    if !ground_speed_kt.is_finite() || !heading_deg.is_finite() || ground_speed_kt <= 0.0 {
        return None;
    }

    let bearing_to_aircraft = bearing_deg(
        observer_latitude,
        observer_longitude,
        aircraft.latitude,
        aircraft.longitude,
    );
    let bearing_from_aircraft_to_observer = (bearing_to_aircraft + 180.0) % 360.0;
    let angular_diff = angular_difference(heading_deg, bearing_from_aircraft_to_observer);

    // At or past a tangential (90-degree) heading the aircraft isn't
    // meaningfully closing on the observer at all -- checked as an angle,
    // not by testing the sign of the resulting closing speed: `cos(90deg)`
    // isn't exactly representable in floating point, so a strictly-tangential
    // heading could otherwise leave a tiny positive "closing speed" and
    // produce a technically-positive but meaningless multi-year ETA instead
    // of `None`.
    if angular_diff >= 90.0 {
        return None;
    }

    // 1 knot = 1.852 km/h. cos(0deg) = full speed when heading directly at
    // the observer, decaying to 0 as the heading approaches tangential.
    let closing_speed_kmh = ground_speed_kt * 1.852 * angular_diff.to_radians().cos();

    // A heading just under 90 degrees passes the angle guard above but still
    // yields a near-zero closing speed, which turns a merely-large distance
    // into a technically-finite but nonsensical multi-hour ETA (AC #5 rules
    // out "a nonsensical negative/infinite value" -- an absurdly large one is
    // the same problem in different clothes). Below this floor there's no
    // meaningful "time until overhead" left to report.
    const MIN_CLOSING_SPEED_KMH: f64 = 5.0;
    if closing_speed_kmh < MIN_CLOSING_SPEED_KMH {
        return None;
    }

    let distance = distance_km(
        observer_latitude,
        observer_longitude,
        aircraft.latitude,
        aircraft.longitude,
    );
    Some((distance / closing_speed_kmh) * 60.0)
}

/// Seconds elapsed since `aircraft.data_timestamp`, for display as "Data
/// Age" (FR-3). Extracts the pattern `visibility_score`'s `freshness_score`
/// already computes inline into its own reusable function -- that existing,
/// already-tested inline calculation is left as-is, this is for callers
/// (like the Detail pane) that need the raw elapsed time itself, not a
/// derived score.
pub fn data_age_seconds(aircraft: &NormalizedAircraft) -> f64 {
    // Clamped at zero -- a `data_timestamp` slightly ahead of the local
    // clock (plausible clock skew, not exotic) would otherwise display a
    // nonsensical negative age, same reasoning as `visibility_score`'s
    // `freshness_score` clamp on this identical underlying computation.
    (chrono::Utc::now()
        .signed_duration_since(aircraft.data_timestamp)
        .num_milliseconds() as f64
        / 1000.0)
        .max(0.0)
}

/// Converts kilometers to statute miles (Epic 4, Story 4.1's Imperial units
/// display) -- 1 km = 0.621371 mi, the standard conversion factor. Distance
/// is stored/computed internally in km throughout this codebase
/// (`distance_km` fields), so Imperial display is the one direction that
/// needs converting; Metric display uses the internal km value as-is.
pub fn km_to_mi(km: f64) -> f64 {
    km * 0.621371
}

/// Converts statute miles to kilometers -- the inverse of `km_to_mi`, needed
/// by `ui/settings.rs`'s Detection Radius rows (Story 8.4):
/// `Config.detection_radius_km` is stored in km regardless of the `Units`
/// setting, so committing a mile-native preset or a mile-entered custom
/// value under Imperial needs this direction too, same "always stored in
/// one unit, converted only for display/edit" pattern `m_to_ft` already
/// established for altitude.
pub fn mi_to_km(mi: f64) -> f64 {
    mi / 0.621371
}

/// Converts feet to meters (Epic 4, Story 4.1's Metric units display) -- 1
/// ft = 0.3048 m exactly (the international foot definition). Altitude is
/// stored internally in feet (`NormalizedAircraft.altitude_ft`), so Metric
/// display is the one direction that needs converting; Imperial display
/// uses the internal feet value as-is.
pub fn ft_to_m(ft: f64) -> f64 {
    ft * 0.3048
}

/// Converts meters to feet -- the inverse of `ft_to_m`, needed by
/// `ui/settings.rs`'s observer-altitude row (Epic 4, review patch):
/// `Config.observer_altitude_m` is stored in meters regardless of the
/// `Units` setting, so displaying/editing it in feet under Imperial needs
/// this direction too, unlike aircraft altitude (already stored in feet).
pub fn m_to_ft(m: f64) -> f64 {
    m / 0.3048
}

/// Converts meters/second to knots (Epic 5, Story 5.1's OpenSky adapter --
/// OpenSky reports `velocity` in m/s, unlike ADS-B Exchange's already-knots
/// `gs` field). 1 m/s = 1.943_844 kt exactly (the international knot
/// definition: 1 kt = 0.514444 m/s). Genuinely provider-independent unit
/// conversion, not OpenSky-specific parsing, so it lives here alongside
/// `km_to_mi`/`ft_to_m`/`m_to_ft` rather than duplicated inline in
/// `adapters/providers/opensky.rs` (architecture AD-1's explicit exception
/// for shared unit-conversion helpers).
pub fn mps_to_kt(mps: f64) -> f64 {
    mps * 1.943_844
}

/// Converts meters/second to feet/minute (Epic 5, Story 5.1's OpenSky
/// adapter -- OpenSky reports `vertical_rate` in m/s, unlike ADS-B
/// Exchange's already-fpm `baro_rate`/`geom_rate` fields). Derived from
/// `m_to_ft` per second times 60 seconds/minute, not a separately
/// hand-typed constant, so this can't drift from `m_to_ft`'s own conversion
/// factor.
pub fn mps_to_fpm(mps: f64) -> f64 {
    m_to_ft(mps) * 60.0
}

/// A simple flat-approximation bounding box `(lamin, lomin, lamax, lomax)`
/// guaranteed to *contain* the circle of radius `radius_km` around
/// `(observer_lat, observer_lon)` -- not an exact geodesic shape (Epic 5,
/// Story 5.1's OpenSky adapter needs this for the `states/all` endpoint's
/// bounding-box query params, which use exactly these names/order). A
/// degree of latitude is ~111.32 km everywhere; a degree of longitude
/// shrinks by `cos(latitude)` moving away from the equator, so `dlon` is
/// derived from `dlat` divided by that cosine. The cosine is floored at a
/// small epsilon before dividing -- near the poles it approaches zero,
/// which would otherwise blow `dlon` up to a huge or infinite value (the
/// same "guard the denominator before it misbehaves" discipline
/// `distance_km`'s `asin` clamp already established elsewhere in this file).
///
/// A non-positive or non-finite `radius_km` is treated as `0.0` (collapsing
/// to the observer's own point) rather than propagating a negative/NaN box.
/// The output is clamped to valid latitude (`[-90, 90]`)/longitude
/// (`[-180, 180]`) ranges -- a large `radius_km` near a pole would otherwise
/// produce an invalid `lamax > 90`. This clamp does **not** handle
/// antimeridian wraparound (a box near longitude ±180 is clipped, not
/// wrapped) -- a disclosed simplification, not full geodesic correctness.
pub fn bounding_box_km(
    observer_lat: f64,
    observer_lon: f64,
    radius_km: f64,
) -> (f64, f64, f64, f64) {
    const KM_PER_DEGREE_LAT: f64 = 111.32;
    const MIN_COS_LAT: f64 = 1e-6;

    let radius_km = if radius_km.is_finite() {
        radius_km.max(0.0)
    } else {
        0.0
    };

    let dlat = radius_km / KM_PER_DEGREE_LAT;
    let cos_lat = observer_lat.to_radians().cos().abs().max(MIN_COS_LAT);
    let dlon = radius_km / (KM_PER_DEGREE_LAT * cos_lat);

    (
        (observer_lat - dlat).clamp(-90.0, 90.0),
        (observer_lon - dlon).clamp(-180.0, 180.0),
        (observer_lat + dlat).clamp(-90.0, 90.0),
        (observer_lon + dlon).clamp(-180.0, 180.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn sample_aircraft(
        latitude: f64,
        longitude: f64,
        altitude_ft: Option<f64>,
        heading_deg: Option<f64>,
        data_timestamp: chrono::DateTime<Utc>,
    ) -> NormalizedAircraft {
        NormalizedAircraft {
            icao_hex: "abc123".to_string(),
            callsign: None,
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
            ground_speed_kt: None,
            vertical_speed_fpm: None,
            heading_deg,
            squawk: None,
            category: None,
            data_timestamp,
        }
    }

    #[test]
    fn distance_km_one_degree_latitude_is_about_111km() {
        let d = distance_km(0.0, 0.0, 1.0, 0.0);
        assert!((d - 111.19).abs() < 0.1, "got {d}");
    }

    #[test]
    fn distance_km_one_degree_longitude_at_equator_is_about_111km() {
        let d = distance_km(0.0, 0.0, 0.0, 1.0);
        assert!((d - 111.19).abs() < 0.1, "got {d}");
    }

    #[test]
    fn distance_km_same_point_is_zero() {
        assert_eq!(distance_km(39.7392, -104.9903, 39.7392, -104.9903), 0.0);
    }

    #[test]
    fn bearing_deg_due_north_is_zero() {
        let b = bearing_deg(0.0, 0.0, 1.0, 0.0);
        assert!(b.abs() < 0.01, "got {b}");
    }

    #[test]
    fn bearing_deg_due_east_is_ninety() {
        let b = bearing_deg(0.0, 0.0, 0.0, 1.0);
        assert!((b - 90.0).abs() < 0.01, "got {b}");
    }

    #[test]
    fn bearing_deg_due_south_is_180() {
        let b = bearing_deg(0.0, 0.0, -1.0, 0.0);
        assert!((b - 180.0).abs() < 0.01, "got {b}");
    }

    #[test]
    fn bearing_deg_due_west_is_270() {
        let b = bearing_deg(0.0, 0.0, 0.0, -1.0);
        assert!((b - 270.0).abs() < 0.01, "got {b}");
    }

    #[test]
    fn compass_abbreviation_maps_all_eight_points() {
        assert_eq!(compass_abbreviation(0.0), "N");
        assert_eq!(compass_abbreviation(45.0), "NE");
        assert_eq!(compass_abbreviation(90.0), "E");
        assert_eq!(compass_abbreviation(135.0), "SE");
        assert_eq!(compass_abbreviation(180.0), "S");
        assert_eq!(compass_abbreviation(225.0), "SW");
        assert_eq!(compass_abbreviation(270.0), "W");
        assert_eq!(compass_abbreviation(315.0), "NW");
        assert_eq!(compass_abbreviation(359.9), "N");
        assert_eq!(compass_abbreviation(337.5), "N", "boundary rounds to N");
    }

    #[test]
    fn compass_direction_name_maps_all_eight_points() {
        assert_eq!(compass_direction_name(0.0), "North");
        assert_eq!(compass_direction_name(45.0), "Northeast");
        assert_eq!(compass_direction_name(90.0), "East");
        assert_eq!(compass_direction_name(135.0), "Southeast");
        assert_eq!(compass_direction_name(180.0), "South");
        assert_eq!(compass_direction_name(225.0), "Southwest");
        assert_eq!(compass_direction_name(270.0), "West");
        assert_eq!(compass_direction_name(315.0), "Northwest");
        assert_eq!(compass_direction_name(359.9), "North");
    }

    #[test]
    fn elevation_deg_aircraft_above_observer_matches_hand_computed_atan2() {
        // 1000m higher than the observer, 10km away horizontally.
        let elevation =
            elevation_deg(Some(0.0), Some(1000.0 / 0.3048), 10.0).expect("should compute");
        let expected = (1000.0_f64 / 10_000.0).atan().to_degrees();
        assert!(
            (elevation - expected).abs() < 0.01,
            "got {elevation}, expected {expected}"
        );
    }

    #[test]
    fn elevation_deg_equal_vertical_and_horizontal_distance_is_exactly_45_degrees() {
        // An independently-verifiable reference point (not derived from
        // re-running the formula under test): when the vertical rise equals
        // the horizontal distance, the elevation angle is exactly 45
        // degrees by definition, regardless of the ft->m conversion factor
        // used to get there.
        let vertical_diff_m = 500.0;
        let horizontal_distance_km = vertical_diff_m / 1000.0;
        let aircraft_altitude_ft = vertical_diff_m / 0.3048;
        let elevation = elevation_deg(
            Some(0.0),
            Some(aircraft_altitude_ft),
            horizontal_distance_km,
        )
        .expect("should compute");
        assert!((elevation - 45.0).abs() < 0.001, "got {elevation}");
    }

    #[test]
    fn elevation_deg_aircraft_below_observer_is_negative() {
        // Observer at 2000m, aircraft at ~500m, 5km away horizontally.
        let elevation =
            elevation_deg(Some(2000.0), Some(500.0 / 0.3048), 5.0).expect("should compute");
        assert!(elevation < 0.0, "got {elevation}, expected negative");
    }

    #[test]
    fn elevation_deg_same_altitude_is_zero() {
        let elevation =
            elevation_deg(Some(100.0), Some(100.0 / 0.3048), 5.0).expect("should compute");
        assert!((elevation - 0.0).abs() < 0.001, "got {elevation}");
    }

    #[test]
    fn elevation_deg_directly_overhead_is_ninety_degrees_no_panic() {
        let elevation = elevation_deg(Some(0.0), Some(1000.0), 0.0).expect("should compute");
        assert!((elevation - 90.0).abs() < 0.001, "got {elevation}");
    }

    #[test]
    fn elevation_deg_missing_aircraft_altitude_is_none() {
        assert!(elevation_deg(Some(0.0), None, 10.0).is_none());
    }

    #[test]
    fn elevation_deg_missing_observer_altitude_defaults_to_sea_level() {
        let with_none = elevation_deg(None, Some(3280.8), 10.0).expect("should compute");
        let with_zero = elevation_deg(Some(0.0), Some(3280.8), 10.0).expect("should compute");
        assert_eq!(with_none, with_zero);
    }

    #[test]
    fn elevation_deg_nan_observer_altitude_is_none() {
        // Reachable via a malformed `observer_altitude_m = nan` in the
        // user's config.toml -- TOML v1.0 allows `nan`/`inf` float literals.
        assert!(elevation_deg(Some(f64::NAN), Some(1000.0), 10.0).is_none());
    }

    #[test]
    fn visibility_score_worked_example_matches_the_epic() {
        // Observer at the origin, 50km detection radius. Aircraft A is
        // higher, farther, and heading toward the observer (approaching).
        // Aircraft B is lower, closer, and heading away (receding). The
        // epic's own worked example: A should outrank B despite being
        // farther away.
        let now = Utc::now();
        let radius_km = 50.0;

        // ~33km north, heading south (180deg) -- straight at the observer.
        let aircraft_a = sample_aircraft(0.3, 0.0, Some(20_000.0), Some(180.0), now);
        // ~5.5km north, heading north (0deg) -- straight away.
        let aircraft_b = sample_aircraft(0.05, 0.0, Some(900.0), Some(0.0), now);

        let score_a = visibility_score(&aircraft_a, 0.0, 0.0, radius_km);
        let score_b = visibility_score(&aircraft_b, 0.0, 0.0, radius_km);

        assert!(
            score_a > score_b,
            "expected higher+farther+approaching (a={score_a}) to outrank lower+closer+receding (b={score_b})"
        );
    }

    #[test]
    fn visibility_score_missing_altitude_uses_low_default() {
        let now = Utc::now();
        let with_none = sample_aircraft(0.1, 0.0, None, Some(90.0), now);
        // 0.3 default == 12,000ft / 40,000ft exactly.
        let with_equivalent = sample_aircraft(0.1, 0.0, Some(12_000.0), Some(90.0), now);

        let score_none = visibility_score(&with_none, 0.0, 0.0, 50.0);
        let score_equivalent = visibility_score(&with_equivalent, 0.0, 0.0, 50.0);
        assert!((score_none - score_equivalent).abs() < 1e-9);
    }

    #[test]
    fn visibility_score_missing_heading_uses_neutral_default() {
        let now = Utc::now();
        let with_none = sample_aircraft(0.1, 0.0, Some(10_000.0), None, now);

        // Neutral (0.5) approaching_score happens at a 90-degree angular
        // difference between heading and the aircraft-to-observer bearing.
        let bearing_to_aircraft = bearing_deg(0.0, 0.0, 0.1, 0.0);
        let bearing_from_aircraft_to_observer = (bearing_to_aircraft + 180.0) % 360.0;
        let neutral_heading = (bearing_from_aircraft_to_observer + 90.0) % 360.0;
        let with_neutral_heading =
            sample_aircraft(0.1, 0.0, Some(10_000.0), Some(neutral_heading), now);

        let score_none = visibility_score(&with_none, 0.0, 0.0, 50.0);
        let score_neutral = visibility_score(&with_neutral_heading, 0.0, 0.0, 50.0);
        assert!((score_none - score_neutral).abs() < 1e-9);
    }

    #[test]
    fn visibility_score_freshness_decays_to_zero_by_sixty_seconds() {
        let stale = Utc::now() - chrono::Duration::seconds(120);
        let aircraft = sample_aircraft(0.1, 0.0, Some(10_000.0), Some(0.0), stale);
        let fresh_equivalent = sample_aircraft(0.1, 0.0, Some(10_000.0), Some(0.0), Utc::now());

        let stale_score = visibility_score(&aircraft, 0.0, 0.0, 50.0);
        let fresh_score = visibility_score(&fresh_equivalent, 0.0, 0.0, 50.0);
        assert!(
            fresh_score > stale_score,
            "fresh ({fresh_score}) should outscore data older than the 60s decay floor ({stale_score})"
        );
    }

    #[test]
    fn visibility_score_distance_is_normalized_to_the_configured_radius() {
        let now = Utc::now();
        // ~11km from the observer.
        let aircraft = sample_aircraft(0.1, 0.0, Some(10_000.0), Some(0.0), now);

        let score_tight_radius = visibility_score(&aircraft, 0.0, 0.0, 20.0);
        let score_wide_radius = visibility_score(&aircraft, 0.0, 0.0, 200.0);
        assert!(
            score_wide_radius > score_tight_radius,
            "the same aircraft should score its distance component more favorably \
             relative to a wider configured radius"
        );
    }

    #[test]
    fn visibility_score_stays_within_zero_to_one_for_negative_altitude() {
        let now = Utc::now();
        let aircraft = sample_aircraft(0.1, 0.0, Some(-500.0), Some(0.0), now);
        let score = visibility_score(&aircraft, 0.0, 0.0, 50.0);
        assert!((0.0..=1.0).contains(&score), "got {score}");
    }

    #[test]
    fn visibility_score_stays_within_zero_to_one_for_clock_skew() {
        // A timestamp ahead of "now" (clock skew) would otherwise make
        // freshness_score exceed 1.0.
        let skewed_future = Utc::now() + chrono::Duration::seconds(30);
        let aircraft = sample_aircraft(0.1, 0.0, Some(10_000.0), Some(0.0), skewed_future);
        let score = visibility_score(&aircraft, 0.0, 0.0, 50.0);
        assert!((0.0..=1.0).contains(&score), "got {score}");
    }

    #[test]
    fn distance_km_near_antipodal_coordinates_does_not_produce_nan() {
        // Antipodal-ish points where floating-point rounding can push the
        // haversine intermediate slightly past asin's [-1, 1] domain.
        let d = distance_km(0.0, 0.0, -0.0000001, 179.9999999);
        assert!(!d.is_nan(), "got {d}");
        assert!(d > 0.0);
    }

    #[test]
    fn eta_overhead_minutes_heading_directly_at_observer_is_distance_over_speed() {
        let now = Utc::now();
        // ~111km north, heading south (180deg) -- straight at the observer.
        let mut aircraft = sample_aircraft(1.0, 0.0, Some(10_000.0), Some(180.0), now);
        aircraft.ground_speed_kt = Some(300.0); // knots

        let eta = eta_overhead_minutes(&aircraft, 0.0, 0.0).expect("should be approaching");
        let distance_km = distance_km(0.0, 0.0, 1.0, 0.0);
        let expected_minutes = (distance_km / (300.0 * 1.852)) * 60.0;
        assert!(
            (eta - expected_minutes).abs() < 0.01,
            "got {eta}, expected {expected_minutes}"
        );
    }

    #[test]
    fn eta_overhead_minutes_heading_directly_away_is_none() {
        let now = Utc::now();
        // North of the observer, heading further north (away).
        let mut aircraft = sample_aircraft(1.0, 0.0, Some(10_000.0), Some(0.0), now);
        aircraft.ground_speed_kt = Some(300.0);
        assert!(eta_overhead_minutes(&aircraft, 0.0, 0.0).is_none());
    }

    #[test]
    fn eta_overhead_minutes_tangential_heading_is_none() {
        let now = Utc::now();
        // North of the observer, heading due east (perpendicular, not closing).
        let mut aircraft = sample_aircraft(1.0, 0.0, Some(10_000.0), Some(90.0), now);
        aircraft.ground_speed_kt = Some(300.0);
        assert!(eta_overhead_minutes(&aircraft, 0.0, 0.0).is_none());
    }

    #[test]
    fn eta_overhead_minutes_near_tangential_heading_with_slow_closing_speed_is_none() {
        let now = Utc::now();
        // North of the observer, heading just shy of due-east (89.5deg
        // angular diff from tangential) at a slow ground speed -- passes the
        // >= 90deg angle guard but the resulting closing speed is still
        // near-zero, which previously produced a nonsensical multi-hour ETA
        // instead of `None`.
        let mut aircraft = sample_aircraft(1.0, 0.0, Some(10_000.0), Some(90.5), now);
        aircraft.ground_speed_kt = Some(10.0);
        assert!(eta_overhead_minutes(&aircraft, 0.0, 0.0).is_none());
    }

    #[test]
    fn eta_overhead_minutes_missing_ground_speed_is_none() {
        let now = Utc::now();
        let aircraft = sample_aircraft(1.0, 0.0, Some(10_000.0), Some(180.0), now);
        assert!(eta_overhead_minutes(&aircraft, 0.0, 0.0).is_none());
    }

    #[test]
    fn eta_overhead_minutes_missing_heading_is_none() {
        let now = Utc::now();
        let mut aircraft = sample_aircraft(1.0, 0.0, Some(10_000.0), None, now);
        aircraft.ground_speed_kt = Some(300.0);
        assert!(eta_overhead_minutes(&aircraft, 0.0, 0.0).is_none());
    }

    #[test]
    fn data_age_seconds_matches_a_known_elapsed_duration() {
        let thirty_seconds_ago = Utc::now() - chrono::Duration::seconds(30);
        let aircraft = sample_aircraft(0.0, 0.0, None, None, thirty_seconds_ago);
        let age = data_age_seconds(&aircraft);
        assert!((age - 30.0).abs() < 1.0, "got {age}");
    }

    #[test]
    fn data_age_seconds_clamps_to_zero_under_clock_skew() {
        let ten_seconds_in_the_future = Utc::now() + chrono::Duration::seconds(10);
        let aircraft = sample_aircraft(0.0, 0.0, None, None, ten_seconds_in_the_future);
        assert_eq!(data_age_seconds(&aircraft), 0.0);
    }

    #[test]
    fn predict_stationary_aircraft_predicts_to_its_own_position() {
        let stale_timestamp = Utc::now() - chrono::Duration::seconds(120);
        let mut aircraft = sample_aircraft(10.0, 20.0, Some(5_000.0), Some(45.0), stale_timestamp);
        aircraft.ground_speed_kt = Some(0.0);

        let prediction = predict(&aircraft).expect("stationary aircraft still predicts");
        assert!((prediction.predicted_latitude - 10.0).abs() < 1e-9);
        assert!((prediction.predicted_longitude - 20.0).abs() < 1e-9);
    }

    #[test]
    fn predict_known_heading_speed_and_age_matches_expected_bearing_and_distance() {
        let an_hour_ago = Utc::now() - chrono::Duration::seconds(3600);
        let mut aircraft = sample_aircraft(0.0, 0.0, Some(35_000.0), Some(90.0), an_hour_ago);
        aircraft.ground_speed_kt = Some(300.0); // knots -- matches this codebase's existing speed-test convention (e.g. eta_overhead_minutes)

        let prediction = predict(&aircraft).expect("should predict");

        // Uses the aircraft's *actual* age at the moment of this check (a few
        // ms later than predict()'s own internal read) rather than a
        // hardcoded 3600.0, matching how `eta_overhead_minutes`'s own tests
        // derive their expected value from the real functions. At 300kt
        // (~0.154 km/s of drift per elapsed second), a 1.0km tolerance
        // gives ~6.5s of scheduling headroom between the two `Utc::now()`
        // reads before this could fail for reasons unrelated to correctness.
        let actual_age_s = data_age_seconds(&aircraft);
        let expected_distance_km = 300.0 * 1.852 * (actual_age_s / 3600.0);
        let actual_distance_km = distance_km(
            0.0,
            0.0,
            prediction.predicted_latitude,
            prediction.predicted_longitude,
        );
        assert!(
            (actual_distance_km - expected_distance_km).abs() < 1.0,
            "got {actual_distance_km}, expected {expected_distance_km}"
        );

        let actual_bearing = bearing_deg(
            0.0,
            0.0,
            prediction.predicted_latitude,
            prediction.predicted_longitude,
        );
        assert!((actual_bearing - 90.0).abs() < 0.5, "got {actual_bearing}");
    }

    #[test]
    fn predict_missing_ground_speed_is_none() {
        let now = Utc::now();
        let aircraft = sample_aircraft(1.0, 0.0, Some(10_000.0), Some(180.0), now);
        assert!(predict(&aircraft).is_none());
    }

    #[test]
    fn predict_missing_heading_is_none() {
        let now = Utc::now();
        let mut aircraft = sample_aircraft(1.0, 0.0, Some(10_000.0), None, now);
        aircraft.ground_speed_kt = Some(300.0);
        assert!(predict(&aircraft).is_none());
    }

    #[test]
    fn predict_negative_ground_speed_is_none() {
        let now = Utc::now();
        let mut aircraft = sample_aircraft(1.0, 0.0, Some(10_000.0), Some(180.0), now);
        aircraft.ground_speed_kt = Some(-5.0);
        assert!(predict(&aircraft).is_none());
    }

    #[test]
    fn predict_confidence_is_high_just_under_sixty_seconds() {
        let just_under_sixty = Utc::now() - chrono::Duration::seconds(55);
        let mut aircraft = sample_aircraft(0.0, 0.0, Some(10_000.0), Some(0.0), just_under_sixty);
        aircraft.ground_speed_kt = Some(100.0);
        let prediction = predict(&aircraft).expect("should predict");
        assert_eq!(prediction.confidence, PredictionConfidence::High);
    }

    #[test]
    fn predict_confidence_is_medium_at_sixty_seconds() {
        let sixty_seconds_ago = Utc::now() - chrono::Duration::seconds(60);
        let mut aircraft = sample_aircraft(0.0, 0.0, Some(10_000.0), Some(0.0), sixty_seconds_ago);
        aircraft.ground_speed_kt = Some(100.0);
        let prediction = predict(&aircraft).expect("should predict");
        assert_eq!(prediction.confidence, PredictionConfidence::Medium);
    }

    #[test]
    fn predict_confidence_is_medium_at_one_hundred_eighty_seconds() {
        let one_eighty_seconds_ago = Utc::now() - chrono::Duration::seconds(180);
        let mut aircraft =
            sample_aircraft(0.0, 0.0, Some(10_000.0), Some(0.0), one_eighty_seconds_ago);
        aircraft.ground_speed_kt = Some(100.0);
        let prediction = predict(&aircraft).expect("should predict");
        assert_eq!(prediction.confidence, PredictionConfidence::Medium);
    }

    #[test]
    fn predict_confidence_is_low_just_over_one_hundred_eighty_seconds() {
        let just_over_one_eighty = Utc::now() - chrono::Duration::seconds(181);
        let mut aircraft =
            sample_aircraft(0.0, 0.0, Some(10_000.0), Some(0.0), just_over_one_eighty);
        aircraft.ground_speed_kt = Some(100.0);
        let prediction = predict(&aircraft).expect("should predict");
        assert_eq!(prediction.confidence, PredictionConfidence::Low);
    }

    #[test]
    fn km_to_mi_converts_known_values() {
        assert!((km_to_mi(1.0) - 0.621371).abs() < 1e-9);
        assert!((km_to_mi(0.0) - 0.0).abs() < 1e-9);
        assert!((km_to_mi(100.0) - 62.1371).abs() < 1e-9);
    }

    #[test]
    fn mi_to_km_converts_known_values() {
        assert!((mi_to_km(0.621371) - 1.0).abs() < 1e-9);
        assert!((mi_to_km(0.0) - 0.0).abs() < 1e-9);
        assert!((mi_to_km(62.1371) - 100.0).abs() < 1e-6);
    }

    #[test]
    fn mi_to_km_and_km_to_mi_round_trip() {
        for km in [0.0, 5.0, 25.0, 100.0, 200.0] {
            assert!((mi_to_km(km_to_mi(km)) - km).abs() < 1e-6);
        }
    }

    #[test]
    fn ft_to_m_converts_known_values() {
        assert!((ft_to_m(1.0) - 0.3048).abs() < 1e-9);
        assert!((ft_to_m(0.0) - 0.0).abs() < 1e-9);
        assert!((ft_to_m(10_000.0) - 3048.0).abs() < 1e-9);
    }

    #[test]
    fn m_to_ft_converts_known_values() {
        assert!((m_to_ft(0.3048) - 1.0).abs() < 1e-9);
        assert!((m_to_ft(0.0) - 0.0).abs() < 1e-9);
        assert!((m_to_ft(3048.0) - 10_000.0).abs() < 1e-6);
    }

    #[test]
    fn m_to_ft_and_ft_to_m_round_trip() {
        for ft in [0.0, 1.0, 1600.0, 35_000.0] {
            assert!((m_to_ft(ft_to_m(ft)) - ft).abs() < 1e-6);
        }
    }

    #[test]
    fn mps_to_kt_converts_known_values() {
        assert!((mps_to_kt(1.0) - 1.943_844).abs() < 1e-6);
        assert!((mps_to_kt(0.0) - 0.0).abs() < 1e-9);
        assert!((mps_to_kt(100.0) - 194.3844).abs() < 1e-4);
    }

    #[test]
    fn mps_to_fpm_converts_known_values() {
        // 1 m/s = 60 m/min = 60 * m_to_ft(1.0) ft/min.
        assert!((mps_to_fpm(1.0) - 196.850_4).abs() < 1e-3);
        assert!((mps_to_fpm(0.0) - 0.0).abs() < 1e-9);
        assert!((mps_to_fpm(-5.0) - (-984.252)).abs() < 1e-2);
    }

    #[test]
    fn bounding_box_km_contains_every_point_within_the_radius_per_independent_haversine_check() {
        let observer_lat = 39.7392;
        let observer_lon = -104.9903;
        let radius_km = 50.0;
        let (lamin, lomin, lamax, lomax) = bounding_box_km(observer_lat, observer_lon, radius_km);

        // A grid of candidate points around the observer, independently
        // distance-checked via `distance_km` (haversine) -- genuinely
        // different math from the flat degrees-approximation
        // `bounding_box_km` itself uses, unlike re-deriving the same
        // formula the implementation uses (which would let a shared bug
        // in that formula go undetected). Every point verified to be
        // within `radius_km` by that independent check must fall inside
        // the returned box.
        let mut checked_at_least_one_point_within_radius = false;
        for dlat_deg in [-1.0, -0.5, -0.1, 0.0, 0.1, 0.5, 1.0] {
            for dlon_deg in [-1.0, -0.5, -0.1, 0.0, 0.1, 0.5, 1.0] {
                let point_lat = observer_lat + dlat_deg;
                let point_lon = observer_lon + dlon_deg;
                let actual_distance = distance_km(observer_lat, observer_lon, point_lat, point_lon);
                if actual_distance <= radius_km {
                    checked_at_least_one_point_within_radius = true;
                    assert!(
                        (lamin..=lamax).contains(&point_lat),
                        "point ({point_lat}, {point_lon}), {actual_distance:.2}km away, should be within the box's latitude range [{lamin}, {lamax}]"
                    );
                    assert!(
                        (lomin..=lomax).contains(&point_lon),
                        "point ({point_lat}, {point_lon}), {actual_distance:.2}km away, should be within the box's longitude range [{lomin}, {lomax}]"
                    );
                }
            }
        }
        assert!(
            checked_at_least_one_point_within_radius,
            "test grid should include at least one point actually within radius_km"
        );
    }

    #[test]
    fn bounding_box_km_near_the_pole_clamps_latitude_to_valid_range() {
        let (lamin, lomin, lamax, lomax) = bounding_box_km(89.9, 0.0, 50.0);
        assert!(!lamin.is_nan() && !lomin.is_nan() && !lamax.is_nan() && !lomax.is_nan());
        assert!(lamin.is_finite() && lomin.is_finite() && lamax.is_finite() && lomax.is_finite());
        // Unclamped this would be ~90.35 -- an invalid latitude.
        assert!(lamax <= 90.0, "got lamax={lamax}");
        assert!(lamin >= -90.0, "got lamin={lamin}");
    }

    #[test]
    fn bounding_box_km_near_the_antimeridian_clamps_longitude_to_valid_range() {
        let (_, lomin, _, lomax) = bounding_box_km(0.0, 179.9, 50.0);
        assert!(lomax <= 180.0, "got lomax={lomax}");
        assert!(lomin >= -180.0, "got lomin={lomin}");
    }

    #[test]
    fn bounding_box_km_zero_radius_collapses_to_the_observer_point() {
        let (lamin, lomin, lamax, lomax) = bounding_box_km(10.0, 20.0, 0.0);
        assert!((lamin - 10.0).abs() < 1e-9);
        assert!((lamax - 10.0).abs() < 1e-9);
        assert!((lomin - 20.0).abs() < 1e-9);
        assert!((lomax - 20.0).abs() < 1e-9);
    }

    #[test]
    fn bounding_box_km_negative_radius_does_not_invert_the_box() {
        let (lamin, lomin, lamax, lomax) = bounding_box_km(10.0, 20.0, -50.0);
        // Treated as radius 0.0 -- collapses to the observer point rather
        // than producing lamin > lamax.
        assert!(lamin <= lamax, "got lamin={lamin}, lamax={lamax}");
        assert!(lomin <= lomax, "got lomin={lomin}, lomax={lomax}");
        assert!((lamin - 10.0).abs() < 1e-9);
        assert!((lomin - 20.0).abs() < 1e-9);
    }

    #[test]
    fn bounding_box_km_nan_radius_does_not_produce_a_nan_box() {
        let (lamin, lomin, lamax, lomax) = bounding_box_km(10.0, 20.0, f64::NAN);
        assert!(!lamin.is_nan() && !lomin.is_nan() && !lamax.is_nan() && !lomax.is_nan());
    }
}
