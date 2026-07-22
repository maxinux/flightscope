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

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct ManualLocation {
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(default)]
pub struct Config {
    pub location: Option<ManualLocation>,
    pub detection_radius_km: f64,
    pub observer_altitude_m: Option<f64>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            location: None,
            detection_radius_km: DEFAULT_RADIUS_KM,
            observer_altitude_m: None,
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
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Io(e) => write!(f, "config I/O error: {e}"),
            ConfigError::Parse(e) => write!(f, "config parse error: {e}"),
            ConfigError::InvalidRadius { radius, .. } => {
                write!(f, "detection_radius_km must be positive, got {radius}")
            }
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
    /// makes `NaN <= 0.0` false, so it needs its own check) IS an error, not
    /// silently clamped.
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

        Ok(config)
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
    }

    #[test]
    fn valid_config_parses_manual_location_and_radius() {
        let f = write_temp_toml(
            r#"
            detection_radius_km = 25.0
            observer_altitude_m = 1600.0

            [location]
            latitude = 39.7392
            longitude = -104.9903
            "#,
        );
        let config = Config::load(f.path()).expect("valid config should parse");
        assert_eq!(config.detection_radius_km, 25.0);
        assert_eq!(config.observer_altitude_m, Some(1600.0));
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
}
