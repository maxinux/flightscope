//! Pure domain logic: `NormalizedAircraft`, `PredictionEngine`, `VisibilityScore`.
//!
//! Zero I/O, zero knowledge of any specific provider, UI toolkit, or storage engine
//! (architecture AD-1). `NormalizedAircraft` is populated starting in Story 1.3
//! (the epics.md AC for that story explicitly says it normalizes provider
//! responses into `NormalizedAircraft` -- this comment previously and
//! incorrectly attributed it to Story 1.4, which only adds `VisibilityScore`).
//! `PredictionEngine` is Story 3.1's job.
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
    let normalized = bearing_deg.rem_euclid(360.0);
    let index = ((normalized + 22.5) / 45.0) as usize % 8;
    DIRECTIONS[index]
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
    let normalized = bearing_deg.rem_euclid(360.0);
    let index = ((normalized + 22.5) / 45.0) as usize % 8;
    DIRECTIONS[index]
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

    let aircraft_altitude_m = aircraft_altitude_ft * 0.3048;
    let vertical_diff_m = aircraft_altitude_m - observer_altitude_m;
    let horizontal_distance_m = distance_km * 1000.0;

    Some(vertical_diff_m.atan2(horizontal_distance_m).to_degrees())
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
}
