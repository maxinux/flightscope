//! Typed `Config`, parsed once from TOML at startup (architecture AD-7).
//!
//! No component re-reads the raw config file after startup; mutation flows
//! through `app` as sole writer (Epic 4, Story 4.1). This story only reads.

use std::path::{Path, PathBuf};

/// Preset detection radii offered in the UI (Epic 4); custom values are also
/// valid per FR5, so this list is not the range boundary -- only zero/negative
/// is actually rejected (see `Config::load`).
pub const RADIUS_PRESETS_KM: [f64; 6] = [5.0, 10.0, 25.0, 50.0, 100.0, 200.0];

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
/// these directly rather than duplicating the bounds.
pub const MIN_REFRESH_INTERVAL_S: f64 = 300.0;
pub const MAX_REFRESH_INTERVAL_S: f64 = 3600.0;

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

/// Which `AircraftProvider` is active. Exactly one variant exists today
/// (`AdsbExchangeSource` is the only implementation in this codebase) --
/// selecting it is a no-op; this exists so the Settings row and persisted
/// config shape are ready for a second provider (FR-21) without another
/// schema migration. See Epic 4 Story 4.1's Dev Notes for why live
/// provider hot-swap is out of scope this story.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    AdsbExchange,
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
            // The only real option -- see `Provider`'s own doc comment.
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
            ConfigError::InvalidRefreshInterval { interval, .. } => {
                write!(
                    f,
                    "refresh_interval_s must be within {MIN_REFRESH_INTERVAL_S}..={MAX_REFRESH_INTERVAL_S}, got {interval}"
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
    /// `refresh_interval_s` (outside `MIN_REFRESH_INTERVAL_S..=MAX_REFRESH_INTERVAL_S`,
    /// or NaN) IS an error, not silently clamped.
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
            || config.refresh_interval_s < MIN_REFRESH_INTERVAL_S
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
            || self.refresh_interval_s < MIN_REFRESH_INTERVAL_S
            || self.refresh_interval_s > MAX_REFRESH_INTERVAL_S
        {
            self.refresh_interval_s = Self::default().refresh_interval_s;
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
}
