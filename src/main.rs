#![warn(clippy::all, rust_2018_idioms)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // hide console window on Windows in release

use flightscope::adapters::location::{
    geoclue::GeoclueSource, gpsd::GpsdSource, manual::ManualSource,
};
use flightscope::adapters::providers::adsb_exchange::AdsbExchangeSource;
use flightscope::app::{AircraftStateManager, resolve_location};
use flightscope::config::{Config, ConfigError, default_config_path};
use flightscope::ports::{Location, LocationSource};

fn main() -> eframe::Result {
    env_logger::init(); // Log to stderr (if you run with `RUST_LOG=debug`).

    // Runs on a background thread so a slow/hung location source (an
    // unanswered Geoclue polkit consent prompt, a firewalled GPSD port)
    // can't stall window creation and regress Story 1.1's NFR1 cold-start
    // budget. Plain `std::thread::spawn`, not `tokio` -- async is reserved
    // for Story 1.3 (architecture AD-5), and this is a one-shot startup task.
    std::thread::spawn(resolve_and_log_location);

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([900.0, 600.0])
        .with_min_inner_size([400.0, 300.0]);

    // The bundled icon is optional -- a decode failure shouldn't prevent the
    // app from starting, so log and fall back to no icon instead of panicking.
    match eframe::icon_data::from_png_bytes(&include_bytes!("../assets/icon-512.png")[..]) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(err) => log::warn!("Failed to load app icon, continuing without it: {err}"),
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "FlightScope",
        native_options,
        Box::new(|cc| Ok(Box::new(flightscope::ui::FlightScopeApp::new(cc)))),
    )
}

/// Reads config and resolves observer location via the FR4 fallback chain
/// (manual → Geoclue → GPSD), logging the outcome. Once a location is known,
/// starts the FR6/FR7 aircraft-fetch loop (Story 1.3) -- can't query
/// "aircraft near here" without a "here." No UI consumes either result yet
/// (Main List doesn't exist until Story 1.4) -- proving both chains actually
/// run at startup is this story's job, not wiring them into rendering.
fn resolve_and_log_location() {
    let config = load_config_or_default();
    let sources = build_sources(&config);

    match resolve_location(&sources) {
        Ok(location) => {
            log::info!(
                "Resolved observer location: lat={}, lon={}, alt_m={:?}",
                location.latitude,
                location.longitude,
                location.altitude_m
            );
            start_aircraft_polling(&config, &location);
        }
        Err(err) => log::warn!(
            "Could not resolve observer location: {err} -- not starting aircraft polling, no location to query with"
        ),
    }
}

/// Loads config from the default path. A missing/unreadable/malformed file
/// falls back to full defaults -- nothing valid to recover. An invalid
/// `detection_radius_km` or `refresh_interval_s` is different: the rest of
/// the file parsed fine, so only the offending field is replaced with its
/// default rather than discarding an otherwise-valid manual `[location]`
/// over a single typo. `Config::load` reports only the *first* invalid field
/// it finds, so the recovered config is also run through `.sanitized()` --
/// if both fields happened to be invalid in the same file, that catches the
/// one `load` didn't report.
fn load_config_or_default() -> Config {
    let config_path = default_config_path();
    match Config::load(&config_path) {
        Ok(config) => config,
        Err(ConfigError::InvalidRadius { radius, partial }) => {
            log::warn!(
                "Invalid detection_radius_km ({radius}) in {} -- using default radius, keeping other settings",
                config_path.display()
            );
            partial.sanitized()
        }
        Err(ConfigError::InvalidRefreshInterval { interval, partial }) => {
            log::warn!(
                "Invalid refresh_interval_s ({interval}) in {} -- using default refresh interval, keeping other settings",
                config_path.display()
            );
            partial.sanitized()
        }
        Err(err) => {
            log::warn!(
                "Failed to load config from {}: {err} -- using defaults",
                config_path.display()
            );
            Config::default()
        }
    }
}

/// Starts the ADS-B Exchange polling loop (single provider only, AC #6) on
/// its own background thread via `AircraftStateManager::start_polling`. No
/// handle needs to be kept alive here -- the spawned thread runs
/// independently of this local `AircraftStateManager`'s lifetime; nothing
/// reads its snapshot yet (Story 1.4's job).
fn start_aircraft_polling(config: &Config, location: &Location) {
    let manager = AircraftStateManager::new();
    let provider = AdsbExchangeSource::new();
    manager.start_polling(
        provider,
        location.latitude,
        location.longitude,
        config.detection_radius_km,
        config.refresh_interval_s,
    );
}

/// Builds the FR4 priority-ordered fallback chain: manual config entry,
/// then Geoclue2, then gpsd.
fn build_sources(config: &Config) -> Vec<Box<dyn LocationSource>> {
    let manual_location = config.location.as_ref().map(|loc| Location {
        latitude: loc.latitude,
        longitude: loc.longitude,
        altitude_m: config.observer_altitude_m,
    });

    vec![
        Box::new(ManualSource::new(manual_location)),
        Box::new(GeoclueSource::new()),
        Box::new(GpsdSource::new()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_sources_orders_manual_geoclue_gpsd() {
        let sources = build_sources(&Config::default());
        let names: Vec<&str> = sources.iter().map(|s| s.name()).collect();
        assert_eq!(names, vec!["manual", "geoclue", "gpsd"]);
    }
}
