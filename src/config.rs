//! Typed `Config`, parsed once from TOML at startup (architecture AD-7).
//!
//! No component re-reads the raw config file after startup; mutation flows
//! through `app` as sole writer (Epic 4, Story 4.1). This story only reads.

use std::path::{Path, PathBuf};

/// Preset detection radii offered in the UI (Epic 4); custom values are also
/// valid per FR5, so this list is not the range boundary -- only zero/negative
/// is actually rejected (see `Config::load`).
pub const RADIUS_PRESETS_KM: [f64; 6] = [5.0, 10.0, 25.0, 50.0, 100.0, 200.0];

/// Mile-native detection-radius presets shown when `Units::Imperial` is
/// active (Story 8.4) -- a separate ladder from `RADIUS_PRESETS_KM`, not a
/// direct unrounded km-to-mi conversion of it, so the displayed numbers stay
/// round in miles the same way `RADIUS_PRESETS_KM`'s are round in km. This
/// story's own disclosed default (FR5 only ever specified presets
/// illustratively); each preset still commits the correct underlying
/// `detection_radius_km` via `domain::mi_to_km`.
pub const RADIUS_PRESETS_MI: [f64; 6] = [2.0, 5.0, 10.0, 20.0, 50.0, 100.0];

/// No default is specified anywhere upstream (PRD/architecture); 50km is the
/// middle preset and a reasonable glanceable-spotting default.
const DEFAULT_RADIUS_KM: f64 = 50.0;

/// NFR4 specifies a 1-5s configurable range, but that range was never
/// checked against the economics of ADS-B Exchange's paid tier (Story 1.3's
/// chosen provider): at 3-5s, continuous polling burns through the ~10,000
/// req/month Community tier quota in well under a day (found during Story
/// 1.3's code review). 300s keeps monthly usage (~8,640 req/mo at 24/7
/// polling) safely under quota; the valid range is widened to match rather
/// than silently allowing a config value that guarantees exhausting a paid
/// key. A deliberate, disclosed deviation from NFR4's literal text, not an
/// oversight -- see Story 1.3's Review Findings.
const DEFAULT_REFRESH_INTERVAL_S: f64 = 300.0;
/// `pub` (Epic 4, Story 4.1) -- `ui/settings.rs`'s inline validation reuses
/// these directly rather than duplicating the bounds. These are ADS-B
/// Exchange's own bounds specifically (Epic 5, Story 5.2) -- kept under
/// their original names since existing call sites already reference them
/// directly by name; `MAX_REFRESH_INTERVAL_S` is shared with every other
/// provider (only the floor and default differ per provider so far).
pub const MIN_REFRESH_INTERVAL_S: f64 = 300.0;
pub const MAX_REFRESH_INTERVAL_S: f64 = 3600.0;
/// OpenSky's free tier allows ~4000 API credits/day (Epic 5) -- a much
/// stricter floor than ADS-B Exchange's, to keep continuous polling at a
/// *typical* detection radius safely under quota (900s / 15min default
/// keeps request *count* far under the daily cap). This is a floor on
/// polling frequency, not a guarantee against exhausting the quota by
/// itself -- OpenSky's actual credit cost per request also scales with
/// query area (its own docs describe this), and `detection_radius_km` has
/// no configured upper bound (see `ui/settings.rs::validate_radius`), so an
/// unusually large custom radius can still burn credits faster than this
/// interval alone implies.
pub const OPENSKY_MIN_REFRESH_INTERVAL_S: f64 = 600.0;
pub const OPENSKY_DEFAULT_REFRESH_INTERVAL_S: f64 = 900.0;

/// The minimum valid `refresh_interval_s` for `provider` (Epic 5, Story
/// 5.2) -- `MAX_REFRESH_INTERVAL_S` stays shared across providers, only the
/// floor differs.
pub fn min_refresh_interval_s(provider: Provider) -> f64 {
    match provider {
        Provider::AdsbExchange => MIN_REFRESH_INTERVAL_S,
        Provider::OpenSky => OPENSKY_MIN_REFRESH_INTERVAL_S,
    }
}

/// The default `refresh_interval_s` for `provider` (Epic 5, Story 5.2) --
/// used by `Config::sanitized` when recovering an out-of-range value, and
/// by `ui/settings.rs` when a Settings-driven provider switch needs to
/// correct a now-invalid interval.
pub fn default_refresh_interval_s(provider: Provider) -> f64 {
    match provider {
        Provider::AdsbExchange => DEFAULT_REFRESH_INTERVAL_S,
        Provider::OpenSky => OPENSKY_DEFAULT_REFRESH_INTERVAL_S,
    }
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ManualLocation {
    pub latitude: f64,
    pub longitude: f64,
}

/// Whether the aircraft snapshot's displayed position is the raw last-known
/// fix (`Off`) or a delay-compensated projection (`Estimated`, FR-9/FR-10).
/// Lowercase TOML values (`prediction_mode = "estimated"`) -- the more
/// natural convention for a human hand-editing the file; no existing
/// precedent in this codebase either way, so this is this story's own
/// reasonable, documented choice.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PredictionMode {
    Off,
    Estimated,
}

/// Display unit system (Epic 4, FR22). Governs distance (km/mi) and altitude
/// (m/ft) formatting only -- ground speed and vertical speed stay in knots/fpm
/// in both modes, the aviation-standard convention regardless of a country's
/// general measurement system (no spec fixes this; this story's own
/// documented default -- see the story's Dev Notes).
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Units {
    Imperial,
    Metric,
}

/// Which `AircraftProvider` is active. Selecting a provider takes effect on
/// the *next app launch*, not live (Epic 5, Story 5.2 Dev Notes) -- live
/// provider hot-swap would require `AircraftProvider` to become
/// dyn-compatible, a change this project has repeatedly evaluated and
/// deferred (Story 3.4, Story 5.2). `"opensky"` matches
/// `OpenSkySource::name()`'s own `"opensky"` string exactly (Story 5.1).
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    AdsbExchange,
    // `snake_case` alone would produce "open_sky" -- overridden per-variant
    // to match `OpenSkySource::name()`'s own `"opensky"` string exactly
    // (Story 5.1).
    #[serde(rename = "opensky")]
    OpenSky,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Config {
    pub location: Option<ManualLocation>,
    pub detection_radius_km: f64,
    pub observer_altitude_m: Option<f64>,
    pub refresh_interval_s: f64,
    pub prediction_mode: PredictionMode,
    pub dark_mode: bool,
    pub units: Units,
    pub provider: Provider,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            location: None,
            detection_radius_km: DEFAULT_RADIUS_KM,
            observer_altitude_m: None,
            refresh_interval_s: DEFAULT_REFRESH_INTERVAL_S,
            // Matches addendum.md's own original proposed schema
            // (`prediction=true`, i.e. *on* by default) -- FR-11's mere
            // enumeration order (listing `Off` first in prose) isn't the
            // same as specifying it as the default.
            prediction_mode: PredictionMode::Estimated,
            // Dark is the DESIGN.md default (matches Story 1.1's original
            // hardcoded default, now made persisted/editable).
            dark_mode: true,
            // No default specified anywhere upstream; Imperial is the less
            // disruptive choice since altitude/speed are already always
            // ft/kt today (see this field's own doc comment).
            units: Units::Imperial,
            // ADS-B Exchange has the lower refresh-interval floor (300s vs
            // OpenSky's 600s) and was this project's original v0.1
            // provider (Story 1.3) -- the less restrictive, already-proven
            // default.
            provider: Provider::AdsbExchange,
        }
    }
}

#[derive(Debug)]
pub enum ConfigError {
    Io(std::io::Error),
    Parse(toml::de::Error),
    /// The rest of the file parsed fine -- `partial` carries it so a caller
    /// can recover a valid manual `[location]` instead of losing it to a
    /// radius typo (only the radius itself needs a fallback).
    InvalidRadius {
        radius: f64,
        partial: Box<Config>,
    },
    /// Same shape/reasoning as `InvalidRadius`, for `refresh_interval_s`
    /// (NFR4: must be within 1.0..=5.0).
    InvalidRefreshInterval {
        interval: f64,
        partial: Box<Config>,
    },
    /// `Config::save`'s serialization failure -- unreachable in practice
    /// today (every `Config` field is a plain serializable type), kept
    /// distinct from `Parse` (a deserialize-side error) rather than
    /// conflating the two directions under one variant.
    Serialize(toml::ser::Error),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Io(e) => write!(f, "config I/O error: {e}"),
            ConfigError::Parse(e) => write!(f, "config parse error: {e}"),
            ConfigError::InvalidRadius { radius, .. } => {
                write!(f, "detection_radius_km must be positive, got {radius}")
            }
            ConfigError::InvalidRefreshInterval { interval, partial } => {
                write!(
                    f,
                    "refresh_interval_s must be within {}..={MAX_REFRESH_INTERVAL_S}, got {interval}",
                    min_refresh_interval_s(partial.provider)
                )
            }
            ConfigError::Serialize(e) => write!(f, "config serialize error: {e}"),
        }
    }
}

impl std::error::Error for ConfigError {}

/// Resolves the config file path via XDG conventions:
/// `$XDG_CONFIG_HOME/flightscope/config.toml`, falling back to
/// `$HOME/.config/flightscope/config.toml`. Uses `std::env` only -- no
/// `dirs`/`directories` crate, this is a one-branch lookup.
pub fn default_config_path() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_default();
            PathBuf::from(home).join(".config")
        });
    base.join("flightscope").join("config.toml")
}

impl Config {
    /// Reads and parses the TOML config file at `path`. A missing file is
    /// not an error -- it means "use defaults" (AD-7: read once, missing ==
    /// first run). An invalid `detection_radius_km` (<= 0, or NaN -- IEEE754
    /// makes `NaN <= 0.0` false, so it needs its own check) or an out-of-range
    /// `refresh_interval_s` (outside `min_refresh_interval_s(config.provider)..=
    /// MAX_REFRESH_INTERVAL_S`, or NaN -- Epic 5, Story 5.2: the floor is
    /// provider-specific, OpenSky's is stricter than ADS-B Exchange's) IS an
    /// error, not silently clamped.
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        let config = match std::fs::read_to_string(path) {
            Ok(raw) => toml::from_str::<Config>(&raw).map_err(ConfigError::Parse)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
            Err(e) => return Err(ConfigError::Io(e)),
        };

        if config.detection_radius_km.is_nan() || config.detection_radius_km <= 0.0 {
            let radius = config.detection_radius_km;
            return Err(ConfigError::InvalidRadius {
                radius,
                partial: Box::new(config),
            });
        }

        if config.refresh_interval_s.is_nan()
            || config.refresh_interval_s < min_refresh_interval_s(config.provider)
            || config.refresh_interval_s > MAX_REFRESH_INTERVAL_S
        {
            let interval = config.refresh_interval_s;
            return Err(ConfigError::InvalidRefreshInterval {
                interval,
                partial: Box::new(config),
            });
        }

        Ok(config)
    }

    /// Writes this config back to `path` as pretty-printed TOML. `app/` is
    /// the sole caller (AD-7: "`app/` also owns whether/when the change is
    /// persisted back to the TOML file") -- `ui/settings.rs` never calls
    /// this directly. Creates the parent directory if it doesn't exist yet
    /// (a fresh install may have no `~/.config/flightscope/` at all).
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let toml_string = toml::to_string_pretty(self).map_err(ConfigError::Serialize)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(ConfigError::Io)?;
        }
        std::fs::write(path, toml_string).map_err(ConfigError::Io)
    }

    /// Corrects any individually-invalid field to its default. `load`
    /// returns on the *first* invalid field it finds, so a caller recovering
    /// a `partial` config from one `ConfigError` variant hasn't verified the
    /// other field is valid -- if both `detection_radius_km` and
    /// `refresh_interval_s` are invalid in the same file, only the one that
    /// triggered the error would otherwise get corrected.
    pub fn sanitized(mut self) -> Self {
        if self.detection_radius_km.is_nan() || self.detection_radius_km <= 0.0 {
            self.detection_radius_km = Self::default().detection_radius_km;
        }
        if self.refresh_interval_s.is_nan()
            || self.refresh_interval_s < min_refresh_interval_s(self.provider)
            || self.refresh_interval_s > MAX_REFRESH_INTERVAL_S
        {
            self.refresh_interval_s = default_refresh_interval_s(self.provider);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A temp file that deletes itself on drop, so tests don't need an
    /// external tempfile crate for what's a one-line need.
    struct TempToml(PathBuf);

    impl TempToml {
        fn new(contents: &str) -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "flightscope-test-config-{}-{n}.toml",
                std::process::id()
            ));
            std::fs::write(&path, contents).expect("write temp config");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempToml {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn write_temp_toml(contents: &str) -> TempToml {
        TempToml::new(contents)
    }

    #[test]
    fn missing_file_returns_defaults() {
        let path = Path::new("/nonexistent/flightscope-test-config.toml");
        let config = Config::load(path).expect("missing file should not error");
        assert_eq!(config.location, None);
        assert_eq!(config.detection_radius_km, DEFAULT_RADIUS_KM);
        assert_eq!(config.observer_altitude_m, None);
        assert_eq!(config.refresh_interval_s, DEFAULT_REFRESH_INTERVAL_S);
    }

    #[test]
    fn valid_config_parses_manual_location_and_radius() {
        let f = write_temp_toml(
            r#"
            detection_radius_km = 25.0
            observer_altitude_m = 1600.0
            refresh_interval_s = 600.0

            [location]
            latitude = 39.7392
            longitude = -104.9903
            "#,
        );
        let config = Config::load(f.path()).expect("valid config should parse");
        assert_eq!(config.detection_radius_km, 25.0);
        assert_eq!(config.observer_altitude_m, Some(1600.0));
        assert_eq!(config.refresh_interval_s, 600.0);
        let loc = config.location.expect("location should be Some");
        assert_eq!(loc.latitude, 39.7392);
        assert_eq!(loc.longitude, -104.9903);
    }

    #[test]
    fn zero_radius_is_rejected() {
        let f = write_temp_toml("detection_radius_km = 0.0\n");
        let err = Config::load(f.path()).expect_err("zero radius should error");
        assert!(matches!(err, ConfigError::InvalidRadius { radius, .. } if radius == 0.0));
    }

    #[test]
    fn negative_radius_is_rejected() {
        let f = write_temp_toml("detection_radius_km = -10.0\n");
        let err = Config::load(f.path()).expect_err("negative radius should error");
        assert!(matches!(err, ConfigError::InvalidRadius { radius, .. } if radius == -10.0));
    }

    #[test]
    fn nan_radius_is_rejected() {
        let f = write_temp_toml("detection_radius_km = nan\n");
        let err = Config::load(f.path()).expect_err("NaN radius should error");
        match err {
            ConfigError::InvalidRadius { radius, .. } => assert!(radius.is_nan()),
            other => panic!("expected InvalidRadius, got {other:?}"),
        }
    }

    #[test]
    fn invalid_radius_error_preserves_other_parsed_fields() {
        let f = write_temp_toml(
            r#"
            detection_radius_km = 0.0
            observer_altitude_m = 1600.0

            [location]
            latitude = 39.7392
            longitude = -104.9903
            "#,
        );
        let err = Config::load(f.path()).expect_err("zero radius should error");
        match err {
            ConfigError::InvalidRadius { partial, .. } => {
                assert_eq!(partial.observer_altitude_m, Some(1600.0));
                let loc = partial
                    .location
                    .expect("manual location should survive a radius error");
                assert_eq!(loc.latitude, 39.7392);
                assert_eq!(loc.longitude, -104.9903);
            }
            other => panic!("expected InvalidRadius, got {other:?}"),
        }
    }

    #[test]
    fn refresh_interval_below_range_is_rejected() {
        let f = write_temp_toml("refresh_interval_s = 0.5\n");
        let err = Config::load(f.path()).expect_err("below-range refresh interval should error");
        assert!(
            matches!(err, ConfigError::InvalidRefreshInterval { interval, .. } if interval == 0.5)
        );
    }

    #[test]
    fn refresh_interval_above_range_is_rejected() {
        let f = write_temp_toml("refresh_interval_s = 3601.0\n");
        let err = Config::load(f.path()).expect_err("above-range refresh interval should error");
        assert!(
            matches!(err, ConfigError::InvalidRefreshInterval { interval, .. } if interval == 3601.0)
        );
    }

    #[test]
    fn nan_refresh_interval_is_rejected() {
        let f = write_temp_toml("refresh_interval_s = nan\n");
        let err = Config::load(f.path()).expect_err("NaN refresh interval should error");
        match err {
            ConfigError::InvalidRefreshInterval { interval, .. } => assert!(interval.is_nan()),
            other => panic!("expected InvalidRefreshInterval, got {other:?}"),
        }
    }

    #[test]
    fn refresh_interval_range_boundaries_are_accepted() {
        let f = write_temp_toml("refresh_interval_s = 300.0\n");
        let config = Config::load(f.path()).expect("300.0 is within range");
        assert_eq!(config.refresh_interval_s, 300.0);

        let f = write_temp_toml("refresh_interval_s = 3600.0\n");
        let config = Config::load(f.path()).expect("3600.0 is within range");
        assert_eq!(config.refresh_interval_s, 3600.0);
    }

    #[test]
    fn invalid_refresh_interval_error_preserves_other_parsed_fields() {
        let f = write_temp_toml(
            r#"
            refresh_interval_s = 0.5
            observer_altitude_m = 1600.0

            [location]
            latitude = 39.7392
            longitude = -104.9903
            "#,
        );
        let err = Config::load(f.path()).expect_err("out-of-range refresh interval should error");
        match err {
            ConfigError::InvalidRefreshInterval { partial, .. } => {
                assert_eq!(partial.observer_altitude_m, Some(1600.0));
                let loc = partial
                    .location
                    .expect("manual location should survive a refresh-interval error");
                assert_eq!(loc.latitude, 39.7392);
                assert_eq!(loc.longitude, -104.9903);
            }
            other => panic!("expected InvalidRefreshInterval, got {other:?}"),
        }
    }

    #[test]
    fn malformed_toml_is_a_parse_error_not_a_panic() {
        let f = write_temp_toml("this is not valid toml {{{");
        let err = Config::load(f.path()).expect_err("malformed toml should error");
        assert!(matches!(err, ConfigError::Parse(_)));
    }

    #[test]
    fn default_config_path_ends_in_flightscope_config_toml() {
        let path = default_config_path();
        assert!(path.ends_with("flightscope/config.toml"));
    }

    #[test]
    fn prediction_mode_off_parses() {
        let f = write_temp_toml("prediction_mode = \"off\"\n");
        let config = Config::load(f.path()).expect("valid prediction_mode should parse");
        assert_eq!(config.prediction_mode, PredictionMode::Off);
    }

    #[test]
    fn prediction_mode_defaults_to_estimated_when_omitted() {
        let f = write_temp_toml("detection_radius_km = 25.0\n");
        let config = Config::load(f.path()).expect("config without prediction_mode should parse");
        assert_eq!(config.prediction_mode, PredictionMode::Estimated);
    }

    #[test]
    fn invalid_prediction_mode_is_a_parse_error() {
        let f = write_temp_toml("prediction_mode = \"banana\"\n");
        let err = Config::load(f.path()).expect_err("invalid prediction_mode should error");
        assert!(matches!(err, ConfigError::Parse(_)));
    }

    #[test]
    fn units_imperial_and_metric_parse() {
        let f = write_temp_toml("units = \"imperial\"\n");
        let config = Config::load(f.path()).expect("valid units should parse");
        assert_eq!(config.units, Units::Imperial);

        let f = write_temp_toml("units = \"metric\"\n");
        let config = Config::load(f.path()).expect("valid units should parse");
        assert_eq!(config.units, Units::Metric);
    }

    #[test]
    fn invalid_units_is_a_parse_error() {
        let f = write_temp_toml("units = \"banana\"\n");
        let err = Config::load(f.path()).expect_err("invalid units should error");
        assert!(matches!(err, ConfigError::Parse(_)));
    }

    #[test]
    fn provider_adsb_exchange_parses() {
        let f = write_temp_toml("provider = \"adsb_exchange\"\n");
        let config = Config::load(f.path()).expect("valid provider should parse");
        assert_eq!(config.provider, Provider::AdsbExchange);
    }

    #[test]
    fn provider_opensky_parses() {
        // refresh_interval_s must be explicit here: the omitted-field
        // default (300.0, ADS-B Exchange's own default) is below OpenSky's
        // 600s floor, which would otherwise fail this config for an
        // unrelated reason (covered separately below).
        let f = write_temp_toml("provider = \"opensky\"\nrefresh_interval_s = 900.0\n");
        let config = Config::load(f.path()).expect("valid provider should parse");
        assert_eq!(config.provider, Provider::OpenSky);
    }

    #[test]
    fn provider_opensky_with_the_omitted_field_default_refresh_interval_is_rejected() {
        // The struct-level default refresh_interval_s (300s, ADS-B
        // Exchange's own) is below OpenSky's 600s floor -- a bare
        // `provider = "opensky"` with nothing else specified is correctly
        // an error, not silently accepted with a mismatched default.
        // `main::load_config_or_default`'s `sanitized()` fallback recovers
        // this to OpenSky's own 900s default at the call site.
        let f = write_temp_toml("provider = \"opensky\"\n");
        let err = Config::load(f.path()).expect_err("omitted-field default is invalid for OpenSky");
        assert!(matches!(err, ConfigError::InvalidRefreshInterval { .. }));
    }

    #[test]
    fn min_refresh_interval_s_differs_per_provider() {
        assert_eq!(
            min_refresh_interval_s(Provider::AdsbExchange),
            MIN_REFRESH_INTERVAL_S
        );
        assert_eq!(
            min_refresh_interval_s(Provider::OpenSky),
            OPENSKY_MIN_REFRESH_INTERVAL_S
        );
    }

    #[test]
    fn default_refresh_interval_s_differs_per_provider() {
        assert_eq!(
            default_refresh_interval_s(Provider::AdsbExchange),
            DEFAULT_REFRESH_INTERVAL_S
        );
        assert_eq!(
            default_refresh_interval_s(Provider::OpenSky),
            OPENSKY_DEFAULT_REFRESH_INTERVAL_S
        );
    }

    #[test]
    fn refresh_interval_below_the_opensky_floor_is_rejected_for_opensky() {
        let f = write_temp_toml("provider = \"opensky\"\nrefresh_interval_s = 300.0\n");
        let err =
            Config::load(f.path()).expect_err("300s is below OpenSky's 600s floor, should error");
        assert!(matches!(
            err,
            ConfigError::InvalidRefreshInterval { interval, .. } if interval == 300.0
        ));
    }

    #[test]
    fn refresh_interval_at_the_opensky_floor_is_accepted_for_opensky() {
        let f = write_temp_toml("provider = \"opensky\"\nrefresh_interval_s = 600.0\n");
        let config = Config::load(f.path()).expect("600s is exactly OpenSky's floor");
        assert_eq!(config.refresh_interval_s, 600.0);
    }

    #[test]
    fn refresh_interval_below_the_opensky_floor_is_still_accepted_for_adsb_exchange() {
        let f = write_temp_toml("provider = \"adsb_exchange\"\nrefresh_interval_s = 300.0\n");
        let config = Config::load(f.path()).expect("300s is valid for ADS-B Exchange");
        assert_eq!(config.refresh_interval_s, 300.0);
    }

    #[test]
    fn sanitized_corrects_an_out_of_range_opensky_interval_to_the_opensky_default() {
        let config = Config {
            provider: Provider::OpenSky,
            refresh_interval_s: 300.0,
            ..Config::default()
        }
        .sanitized();
        assert_eq!(
            config.refresh_interval_s,
            OPENSKY_DEFAULT_REFRESH_INTERVAL_S
        );
    }

    #[test]
    fn sanitized_leaves_a_valid_opensky_interval_untouched() {
        let config = Config {
            provider: Provider::OpenSky,
            refresh_interval_s: 1200.0,
            ..Config::default()
        }
        .sanitized();
        assert_eq!(config.refresh_interval_s, 1200.0);
    }

    #[test]
    fn invalid_refresh_interval_display_reports_the_opensky_range_for_opensky() {
        let f = write_temp_toml("provider = \"opensky\"\nrefresh_interval_s = 300.0\n");
        let err = Config::load(f.path()).expect_err("should error");
        let message = err.to_string();
        assert!(
            message.contains(&OPENSKY_MIN_REFRESH_INTERVAL_S.to_string()),
            "expected message to report the OpenSky floor, got: {message}"
        );
    }

    #[test]
    fn invalid_provider_is_a_parse_error() {
        let f = write_temp_toml("provider = \"banana\"\n");
        let err = Config::load(f.path()).expect_err("invalid provider should error");
        assert!(matches!(err, ConfigError::Parse(_)));
    }

    #[test]
    fn new_fields_default_when_omitted() {
        let f = write_temp_toml("detection_radius_km = 25.0\n");
        let config = Config::load(f.path()).expect("config without new fields should parse");
        assert!(config.dark_mode);
        assert_eq!(config.units, Units::Imperial);
        assert_eq!(config.provider, Provider::AdsbExchange);
    }

    #[test]
    fn save_then_load_round_trips_every_field() {
        let dir = std::env::temp_dir().join(format!(
            "flightscope-test-config-savedir-{}-{}",
            std::process::id(),
            {
                static COUNTER: AtomicU32 = AtomicU32::new(0);
                COUNTER.fetch_add(1, Ordering::Relaxed)
            }
        ));
        let path = dir.join("config.toml");

        let config = Config {
            location: Some(ManualLocation {
                latitude: 39.7392,
                longitude: -104.9903,
            }),
            detection_radius_km: 75.0,
            observer_altitude_m: Some(1600.0),
            refresh_interval_s: 600.0,
            prediction_mode: PredictionMode::Off,
            dark_mode: false,
            units: Units::Metric,
            provider: Provider::AdsbExchange,
        };

        config
            .save(&path)
            .expect("save should succeed, creating the parent dir");
        let loaded = Config::load(&path).expect("saved config should load back");
        assert_eq!(loaded, config);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn opensky_provider_round_trips_through_save_and_load() {
        // Review patch: the existing round-trip test above only ever
        // constructs `Provider::AdsbExchange`, so `Provider::OpenSky`'s
        // `Serialize` direction (does it actually emit `"opensky"`, not
        // just parse it back from a hand-written string?) was never
        // exercised by any test -- this is the real `Config::save` ->
        // `Config::load` path `AircraftStateManager::persist_config` uses
        // in production.
        let dir = std::env::temp_dir().join(format!(
            "flightscope-test-config-opensky-savedir-{}-{}",
            std::process::id(),
            {
                static COUNTER: AtomicU32 = AtomicU32::new(0);
                COUNTER.fetch_add(1, Ordering::Relaxed)
            }
        ));
        let path = dir.join("config.toml");

        let config = Config {
            provider: Provider::OpenSky,
            refresh_interval_s: OPENSKY_DEFAULT_REFRESH_INTERVAL_S,
            ..Config::default()
        };

        config
            .save(&path)
            .expect("save should succeed, creating the parent dir");

        // Asserts the raw serialized form specifically, not just that
        // round-tripping happens to be symmetric -- proves `Serialize`
        // actually emits the exact `"opensky"` string `OpenSkySource::name()`
        // expects, not `"open_sky"` (what plain `snake_case` alone would
        // have produced) or anything else.
        let raw = std::fs::read_to_string(&path).expect("saved file should be readable");
        assert!(
            raw.contains("provider = \"opensky\""),
            "expected serialized TOML to contain provider = \"opensky\", got:\n{raw}"
        );

        let loaded = Config::load(&path).expect("saved config should load back");
        assert_eq!(loaded, config);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
