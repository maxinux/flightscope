#![warn(clippy::all, rust_2018_idioms)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // hide console window on Windows in release

use std::sync::{Arc, Mutex};

use flightscope::adapters::cache::sqlite::{SqliteCache, default_cache_db_path};
use flightscope::adapters::location::{
    geoclue::GeoclueSource, gpsd::GpsdSource, manual::ManualSource,
};
use flightscope::adapters::logos::avs_io::AvsIoSource;
use flightscope::adapters::logos::manufacturer_static::StaticManufacturerLogoSource;
use flightscope::adapters::providers::adsb_exchange::AdsbExchangeSource;
use flightscope::adapters::providers::opensky::OpenSkySource;
use flightscope::adapters::route::adsbdb::AdsbdbSource;
use flightscope::app::{
    AircraftStateManager, LivePollParams, ObserverLocationState, resolve_location,
};
use flightscope::config::{Config, ConfigError, Provider, default_config_path};
use flightscope::ports::{Location, LocationSource};

fn main() -> eframe::Result {
    env_logger::init(); // Log to stderr (if you run with `RUST_LOG=debug`).

    // A local file read, not I/O that can hang -- safe to do synchronously
    // here without regressing NFR1's cold-start budget (unlike location
    // resolution below, which genuinely can block on Geoclue/gpsd and must
    // stay backgrounded).
    let config = load_config_or_default();

    let config_path = default_config_path();
    // `Arc`-wrapped (Story 4.1) -- `manager` is moved into the background
    // polling thread below, but `ui/`'s `FlightScopeApp` also needs to call
    // `apply_settings_change`/`persist_config` on it directly (a Settings
    // commit), which a plain by-value move would make impossible; every
    // other piece of shared state already went through `Arc<Mutex<_>>`
    // handles, `manager` itself just needed the same treatment once it
    // gained callable mutation methods `ui/` invokes.
    let manager = Arc::new(AircraftStateManager::new());
    let aircraft_snapshot = manager.snapshot_handle();
    let data_source_status = manager.data_source_status_handle();
    let top_routes = manager.top_routes_handle();
    let resolved_metadata = manager.resolved_metadata_handle();
    // `manager` now owns `observer_location` (Story 4.1 -- `app/` needs to
    // be its sole writer once Settings-driven changes can update it too),
    // rather than `main.rs` creating and separately threading its own copy.
    let observer_location = manager.observer_location_handle();

    {
        let config = config.clone();
        let manager = Arc::clone(&manager);
        let observer_location = Arc::clone(&observer_location);
        // Runs on a background thread so a slow/hung location source (an
        // unanswered Geoclue polkit consent prompt, a firewalled GPSD port)
        // can't stall window creation and regress Story 1.1's NFR1 cold-start
        // budget.
        std::thread::spawn(move || {
            resolve_and_start_polling(config, manager, observer_location);
        });
    }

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
        Box::new(move |cc| {
            // Registers the byte-decoding image loader `egui::Image::from_bytes`
            // needs (Story 8.1) -- only the `image` feature is enabled (see
            // Cargo.toml), never `http`: `app/` fetches airline logo bytes on
            // its own polling cycle (AD-5 -- the render loop never `.await`s a
            // network call directly), `ui/` only decodes bytes already fetched.
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(flightscope::ui::FlightScopeApp::new(
                cc,
                aircraft_snapshot,
                observer_location,
                data_source_status,
                top_routes,
                resolved_metadata,
                manager,
                config,
                config_path,
            )))
        }),
    )
}

/// Resolves observer location via the FR4 fallback chain (manual → Geoclue
/// → GPSD) on this background thread -- location resolution can genuinely
/// block (an unanswered Geoclue polkit prompt, a firewalled GPSD port), so
/// it must stay off the render thread. Publishes the outcome (`Resolved` or
/// definitively `Failed`, never left `Pending` forever) for `ui/` to read,
/// and starts the FR6/FR7 aircraft-fetch loop (Story 1.3) on success.
fn resolve_and_start_polling(
    config: Config,
    manager: Arc<AircraftStateManager>,
    observer_location: Arc<Mutex<ObserverLocationState>>,
) {
    let sources = build_sources(&config);

    let state = match resolve_location(&sources) {
        Ok(location) => {
            log::info!(
                "Resolved observer location: lat={}, lon={}, alt_m={:?}",
                location.latitude,
                location.longitude,
                location.altitude_m
            );

            let cache = match SqliteCache::open(&default_cache_db_path()) {
                Ok(cache) => Some(cache),
                Err(err) => {
                    log::warn!("Could not open local cache, continuing without it: {err}");
                    None
                }
            };

            let params = LivePollParams {
                latitude: location.latitude,
                longitude: location.longitude,
                observer_altitude_m: location.altitude_m,
                radius_km: config.detection_radius_km,
                refresh_interval_s: config.refresh_interval_s,
                prediction_mode: config.prediction_mode,
            };
            // Epic 5, Story 5.2 (AC #3): branches once on `config.provider`
            // to choose which concrete `AircraftProvider` to construct --
            // `start_polling` stays generic over one concrete `P` per call
            // (monomorphized per arm), no `Box<dyn AircraftProvider>`/
            // dynamic dispatch introduced. Same sanctioned-branch category
            // as `build_sources`'s own provider-selection logic below, just
            // for `AircraftProvider` instead of `LocationSource`.
            match config.provider {
                Provider::AdsbExchange => {
                    manager.start_polling(
                        AdsbExchangeSource::new(),
                        cache,
                        Some(AdsbdbSource::new()),
                        Some(AvsIoSource::new()),
                        Some(StaticManufacturerLogoSource::new()),
                        params,
                    );
                }
                Provider::OpenSky => {
                    manager.start_polling(
                        OpenSkySource::new(),
                        cache,
                        Some(AdsbdbSource::new()),
                        Some(AvsIoSource::new()),
                        Some(StaticManufacturerLogoSource::new()),
                        params,
                    );
                }
            }

            ObserverLocationState::Resolved(location)
        }
        Err(err) => {
            log::warn!(
                "Could not resolve observer location: {err} -- not starting aircraft polling, no location to query with"
            );
            ObserverLocationState::Failed
        }
    };
    *observer_location
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = state;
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
