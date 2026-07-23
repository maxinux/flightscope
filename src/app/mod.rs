//! The Aircraft State Manager.
//!
//! Sole writer of aircraft state (architecture AD-2): owns all
//! source-fallback decisions (location, provider failover), publishes the
//! single `DataSourceStatus` value every UI surface reads from, and is the
//! sole writer of config mutations (AD-7). Story 1.2 introduced
//! location-fallback orchestration as a free function. Story 1.3 adds the
//! real `AircraftStateManager` struct -- single-provider only (AC #6);
//! multi-provider failover and `DataSourceStatus` are FR-8/Story 3.4's job.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::config::PredictionMode;
use crate::domain::{self, NormalizedAircraft, Prediction};
use crate::ports::{AircraftProvider, Cache, LocationError, LocationSource};

// Re-exported so `ui/` can depend on `app/`'s public API instead of
// reaching into `ports/` directly (AD-1: "ui/ depends only on app/'s public
// state/API -- never directly on adapters/ or ports/").
pub use crate::ports::Location;

/// The observer's location as `app/` understands it. `ui/` reads this
/// instead of a bare `Option<Location>` so a definitive resolution failure
/// (every `LocationSource` in the FR4 chain failed) is distinguishable from
/// "still resolving" -- without this, a failure and an in-progress
/// resolution both look like "nothing yet" and the UI would show a loading
/// state forever with no feedback.
#[derive(Debug, Clone)]
pub enum ObserverLocationState {
    Pending,
    Resolved(Location),
    Failed,
}

/// All `LocationSource` attempts that failed, in the order they were tried
/// -- so a caller can see all sources were tried and why each failed, not
/// just the last one (architecture AD-2: `app/` owns the full fallback
/// decision, so `app/` is where the full attempt history belongs).
#[derive(Debug)]
pub struct LocationResolutionError {
    pub attempts: Vec<(&'static str, LocationError)>,
}

impl std::fmt::Display for LocationResolutionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no location resolved after trying: ")?;
        for (i, (name, err)) in self.attempts.iter().enumerate() {
            if i > 0 {
                write!(f, ", ")?;
            }
            write!(f, "{name} ({err})")?;
        }
        Ok(())
    }
}

impl std::error::Error for LocationResolutionError {}

/// Tries each source in `sources`, in the given (priority) order, returning
/// the first successful `Location`. If every source fails, returns a
/// `LocationResolutionError` carrying every attempt's name and error --
/// never just the last one. No caching/memoization: calling this again
/// re-attempts every source from scratch, which is what "falls back without
/// requiring a restart" (FR4) needs.
pub fn resolve_location(
    sources: &[Box<dyn LocationSource>],
) -> Result<Location, LocationResolutionError> {
    let mut attempts = Vec::with_capacity(sources.len());
    for source in sources {
        match source.fetch() {
            Ok(location) => return Ok(location),
            Err(err) => attempts.push((source.name(), err)),
        }
    }
    Err(LocationResolutionError { attempts })
}

/// A fetched aircraft paired with its (optional) delay-compensated position
/// projection -- the "joined" shape AD-4 describes. Defined in `app/` (not
/// `domain/`) since it's specifically the *published-snapshot* shape `app/`
/// owns, the same reasoning `ObserverLocationState` already lives in `app/`
/// rather than `domain/` or `ports/`.
#[derive(Debug, Clone)]
pub struct AircraftWithPrediction {
    pub aircraft: NormalizedAircraft,
    pub prediction: Option<Prediction>,
}

/// Holds the latest fetched aircraft snapshot behind shared state, and owns
/// the background tokio-driven polling loop that keeps it fresh -- the
/// concrete form of AD-5's "the app layer hands the UI a snapshot (channel
/// or shared state), not a future." Story 1.4 is the first `ui/` consumer,
/// via `snapshot_handle()`.
pub struct AircraftStateManager {
    snapshot: Arc<Mutex<Vec<AircraftWithPrediction>>>,
}

impl AircraftStateManager {
    pub fn new() -> Self {
        Self {
            snapshot: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// The latest fetched aircraft, or empty if no fetch has succeeded yet.
    /// Recovers from a poisoned lock rather than panicking (`unwrap_or_else`
    /// on the poison error) -- once `ui/` calls this from the render loop
    /// (Story 1.4), a poisoned mutex must not crash the whole app; it just
    /// means the last-known data is returned instead.
    pub fn snapshot(&self) -> Vec<AircraftWithPrediction> {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// A cheap `Arc::clone` of the internal snapshot, freely shareable with
    /// `ui/` without needing `AircraftStateManager` itself to be `Clone` or
    /// wrapped in an outer `Arc<Mutex<...>>` (which would be redundant
    /// double-locking).
    pub fn snapshot_handle(&self) -> Arc<Mutex<Vec<AircraftWithPrediction>>> {
        Arc::clone(&self.snapshot)
    }

    /// Starts polling `provider` on its own dedicated OS thread running a
    /// single-threaded tokio runtime -- `eframe::run_native` blocks the main
    /// thread with its own event loop, so this can't run there (AD-5: never
    /// block the render loop). Single provider only (AC #6): no
    /// fallback/failover chain like `resolve_location`'s `Vec<Box<dyn
    /// LocationSource>>` -- a `ProviderError` is logged and the loop simply
    /// ticks again, never panicking or tearing down the thread.
    ///
    /// `prediction_mode` gates `domain::predict` (AD-4's "join... when
    /// building the UI snapshot"): computed once per successful fetch, at
    /// the same cadence normalization already runs at -- never per render
    /// frame, which is what satisfies NFR7 by construction rather than a
    /// runtime timing check. Each `AircraftWithPrediction` is built directly
    /// from the same `NormalizedAircraft` its `Prediction` was computed
    /// from, in one pass, so pairing is correct by construction -- no
    /// separate ICAO-Hex-keyed lookup step is needed.
    ///
    /// `cache` is `Option<C>`, not a plain required generic like `P` --
    /// unlike the provider, a missing/unavailable cache is a fully
    /// supported, graceful degradation (Story 3.3 AD-6): the app already
    /// works today with zero cache, so `None` just skips the upsert step
    /// below rather than blocking anything. Every fetched aircraft is
    /// upserted into the cache (when present) each cycle -- write failures
    /// are logged, never panicking or corrupting the snapshot update itself
    /// (same "logged, loop simply ticks again" resilience shape the
    /// existing `Err(err) => ...` arm below already uses for provider
    /// failures).
    #[allow(clippy::too_many_arguments)] // each parameter is independently justified above; a config-struct wrapper isn't warranted by this story's scope
    pub fn start_polling<P, C>(
        &self,
        provider: P,
        cache: Option<C>,
        latitude: f64,
        longitude: f64,
        radius_km: f64,
        refresh_interval_s: f64,
        prediction_mode: PredictionMode,
    ) where
        P: AircraftProvider + Send + 'static,
        C: Cache + Send + 'static,
    {
        let snapshot = Arc::clone(&self.snapshot);
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("current-thread tokio runtime should build");
            runtime.block_on(async move {
                let mut interval =
                    tokio::time::interval(Duration::from_secs_f64(refresh_interval_s));
                loop {
                    interval.tick().await;
                    match provider.fetch(latitude, longitude, radius_km).await {
                        Ok(aircraft) => {
                            let count = aircraft.len();
                            let with_predictions: Vec<AircraftWithPrediction> = aircraft
                                .into_iter()
                                .map(|aircraft| {
                                    let prediction = match prediction_mode {
                                        PredictionMode::Estimated => domain::predict(&aircraft),
                                        PredictionMode::Off => None,
                                    };
                                    AircraftWithPrediction {
                                        aircraft,
                                        prediction,
                                    }
                                })
                                .collect();
                            // Publish the snapshot before touching the cache --
                            // cache writes are synchronous SQLite I/O and
                            // shouldn't delay how promptly freshly-fetched
                            // aircraft become visible in the UI. Only clones
                            // `with_predictions` when a cache is actually
                            // configured, so the no-cache path (the common
                            // case today, since main.rs falls back to `None`
                            // on open failure) pays nothing extra.
                            let to_cache = cache.as_ref().map(|_| with_predictions.clone());
                            *snapshot
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner()) =
                                with_predictions;
                            log::info!("Fetched {count} aircraft from {}", provider.name());
                            if let (Some(cache), Some(to_cache)) = (&cache, to_cache) {
                                for entry in &to_cache {
                                    if let Err(err) = cache.upsert_aircraft(&entry.aircraft) {
                                        log::warn!(
                                            "Failed to cache aircraft {}: {err}",
                                            entry.aircraft.icao_hex
                                        );
                                    }
                                }
                            }
                        }
                        Err(err) => {
                            log::warn!("Aircraft fetch from {} failed: {err}", provider.name());
                        }
                    }
                }
            });
        });
    }
}

impl Default for AircraftStateManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeSource {
        name: &'static str,
        result: fn() -> Result<Location, LocationError>,
    }

    impl LocationSource for FakeSource {
        fn name(&self) -> &'static str {
            self.name
        }
        fn fetch(&self) -> Result<Location, LocationError> {
            (self.result)()
        }
    }

    fn ok_location() -> Result<Location, LocationError> {
        Ok(Location {
            latitude: 1.0,
            longitude: 2.0,
            altitude_m: None,
        })
    }

    fn unavailable() -> Result<Location, LocationError> {
        Err(LocationError::Unavailable)
    }

    fn not_configured() -> Result<Location, LocationError> {
        Err(LocationError::NotConfigured)
    }

    #[test]
    fn first_source_succeeding_short_circuits() {
        // A source that would panic if called proves the second source was
        // never reached.
        struct PanicsIfCalled;
        impl LocationSource for PanicsIfCalled {
            fn name(&self) -> &'static str {
                "panics_if_called"
            }
            fn fetch(&self) -> Result<Location, LocationError> {
                panic!("second source should not be called when the first succeeds");
            }
        }

        let sources: Vec<Box<dyn LocationSource>> = vec![
            Box::new(FakeSource {
                name: "first",
                result: ok_location,
            }),
            Box::new(PanicsIfCalled),
        ];
        let location = resolve_location(&sources).expect("first source should resolve");
        assert_eq!(location.latitude, 1.0);
        assert_eq!(location.longitude, 2.0);
    }

    #[test]
    fn first_fails_second_succeeds() {
        let sources: Vec<Box<dyn LocationSource>> = vec![
            Box::new(FakeSource {
                name: "manual",
                result: not_configured,
            }),
            Box::new(FakeSource {
                name: "geoclue",
                result: ok_location,
            }),
        ];
        let location = resolve_location(&sources).expect("second source should resolve");
        assert_eq!(location.latitude, 1.0);
    }

    #[test]
    fn all_fail_returns_full_attempt_history() {
        let sources: Vec<Box<dyn LocationSource>> = vec![
            Box::new(FakeSource {
                name: "manual",
                result: not_configured,
            }),
            Box::new(FakeSource {
                name: "geoclue",
                result: unavailable,
            }),
            Box::new(FakeSource {
                name: "gpsd",
                result: unavailable,
            }),
        ];
        let err = resolve_location(&sources).expect_err("all sources fail, should error");
        assert_eq!(err.attempts.len(), 3);
        assert_eq!(err.attempts[0].0, "manual");
        assert!(matches!(err.attempts[0].1, LocationError::NotConfigured));
        assert_eq!(err.attempts[1].0, "geoclue");
        assert_eq!(err.attempts[2].0, "gpsd");
    }

    #[test]
    fn resolving_again_reattempts_every_source_no_caching() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static CALLS: AtomicU32 = AtomicU32::new(0);

        struct CountingSource;
        impl LocationSource for CountingSource {
            fn name(&self) -> &'static str {
                "counting"
            }
            fn fetch(&self) -> Result<Location, LocationError> {
                CALLS.fetch_add(1, Ordering::SeqCst);
                unavailable()
            }
        }

        let sources: Vec<Box<dyn LocationSource>> = vec![Box::new(CountingSource)];
        let _ = resolve_location(&sources);
        let _ = resolve_location(&sources);
        assert_eq!(
            CALLS.load(Ordering::SeqCst),
            2,
            "no restart required (FR4) -- calling resolve_location again must re-try, not reuse a cached failure"
        );
    }

    use crate::ports::ProviderError;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

    struct FakeProvider {
        calls: Arc<AtomicUsize>,
        result: fn() -> Result<Vec<NormalizedAircraft>, ProviderError>,
    }

    impl AircraftProvider for FakeProvider {
        fn name(&self) -> &'static str {
            "fake"
        }
        async fn fetch(
            &self,
            _latitude: f64,
            _longitude: f64,
            _radius_km: f64,
        ) -> Result<Vec<NormalizedAircraft>, ProviderError> {
            self.calls.fetch_add(1, AtomicOrdering::SeqCst);
            (self.result)()
        }
    }

    use crate::ports::CacheError;

    /// A `Cache` that always succeeds and does nothing -- for tests that
    /// aren't about cache behavior and shouldn't need a real one.
    struct NoOpCache;

    impl Cache for NoOpCache {
        fn upsert_aircraft(&self, _aircraft: &NormalizedAircraft) -> Result<(), CacheError> {
            Ok(())
        }
        fn get_aircraft(&self, _icao_hex: &str) -> Result<Option<NormalizedAircraft>, CacheError> {
            Ok(None)
        }
    }

    /// A `Cache` that records every `upsert_aircraft` call's argument,
    /// mirroring `FakeProvider`'s own `calls: Arc<AtomicUsize>` counting
    /// precedent, but recording the actual data instead of just a count.
    struct RecordingCache {
        upserted: Arc<Mutex<Vec<NormalizedAircraft>>>,
    }

    impl Cache for RecordingCache {
        fn upsert_aircraft(&self, aircraft: &NormalizedAircraft) -> Result<(), CacheError> {
            self.upserted
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(aircraft.clone());
            Ok(())
        }
        fn get_aircraft(&self, _icao_hex: &str) -> Result<Option<NormalizedAircraft>, CacheError> {
            Ok(None)
        }
    }

    /// A `Cache` whose writes always fail -- for AC #4: a failing cache
    /// must not panic the polling loop or prevent the snapshot from
    /// updating.
    struct FailingCache;

    impl Cache for FailingCache {
        fn upsert_aircraft(&self, _aircraft: &NormalizedAircraft) -> Result<(), CacheError> {
            Err(CacheError::QueryFailed("simulated failure".to_string()))
        }
        fn get_aircraft(&self, _icao_hex: &str) -> Result<Option<NormalizedAircraft>, CacheError> {
            Ok(None)
        }
    }

    fn sample_aircraft() -> NormalizedAircraft {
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
            latitude: 1.0,
            longitude: 2.0,
            altitude_ft: None,
            ground_speed_kt: None,
            vertical_speed_fpm: None,
            heading_deg: None,
            squawk: None,
            category: None,
            data_timestamp: chrono::Utc::now(),
        }
    }

    fn wait_until<F: Fn() -> bool>(check: F, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            if check() {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn snapshot_updates_after_a_successful_fetch() {
        let manager = AircraftStateManager::new();
        assert!(manager.snapshot().is_empty());

        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || Ok(vec![sample_aircraft()]),
        };
        manager.start_polling(
            provider,
            Option::<NoOpCache>::None,
            0.0,
            0.0,
            50.0,
            0.05,
            PredictionMode::Off,
        );

        assert!(
            wait_until(|| !manager.snapshot().is_empty(), Duration::from_secs(2)),
            "snapshot should be populated after at least one successful fetch"
        );
        assert_eq!(manager.snapshot()[0].aircraft.icao_hex, "abc123");
    }

    #[test]
    fn provider_error_does_not_panic_or_corrupt_existing_snapshot() {
        let manager = AircraftStateManager::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = FakeProvider {
            calls: Arc::clone(&calls),
            result: || Err(ProviderError::Unavailable),
        };
        manager.start_polling(
            provider,
            Option::<NoOpCache>::None,
            0.0,
            0.0,
            50.0,
            0.05,
            PredictionMode::Off,
        );

        assert!(
            wait_until(
                || calls.load(AtomicOrdering::SeqCst) >= 1,
                Duration::from_secs(2)
            ),
            "fake provider should have been called at least once"
        );
        // Still empty -- a failed fetch must not corrupt/replace the
        // snapshot with garbage, and the polling loop must not have panicked.
        assert!(manager.snapshot().is_empty());
    }

    fn sample_aircraft_with_speed_and_heading() -> NormalizedAircraft {
        let mut aircraft = sample_aircraft();
        aircraft.ground_speed_kt = Some(300.0);
        aircraft.heading_deg = Some(180.0);
        aircraft
    }

    #[test]
    fn prediction_estimated_mode_attaches_a_prediction_when_speed_and_heading_present() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || Ok(vec![sample_aircraft_with_speed_and_heading()]),
        };
        manager.start_polling(
            provider,
            Option::<NoOpCache>::None,
            0.0,
            0.0,
            50.0,
            0.05,
            PredictionMode::Estimated,
        );

        assert!(
            wait_until(|| !manager.snapshot().is_empty(), Duration::from_secs(2)),
            "snapshot should be populated after at least one successful fetch"
        );
        assert!(manager.snapshot()[0].prediction.is_some());
    }

    #[test]
    fn prediction_off_mode_never_attaches_a_prediction() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || Ok(vec![sample_aircraft_with_speed_and_heading()]),
        };
        manager.start_polling(
            provider,
            Option::<NoOpCache>::None,
            0.0,
            0.0,
            50.0,
            0.05,
            PredictionMode::Off,
        );

        assert!(
            wait_until(|| !manager.snapshot().is_empty(), Duration::from_secs(2)),
            "snapshot should be populated after at least one successful fetch"
        );
        assert!(manager.snapshot()[0].prediction.is_none());
    }

    fn second_sample_aircraft() -> NormalizedAircraft {
        let mut aircraft = sample_aircraft();
        aircraft.icao_hex = "def456".to_string();
        aircraft
    }

    #[test]
    fn a_successful_fetch_upserts_every_aircraft_into_the_cache() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || Ok(vec![sample_aircraft(), second_sample_aircraft()]),
        };
        let upserted = Arc::new(Mutex::new(Vec::new()));
        let cache = RecordingCache {
            upserted: Arc::clone(&upserted),
        };
        manager.start_polling(
            provider,
            Some(cache),
            0.0,
            0.0,
            50.0,
            0.05,
            PredictionMode::Off,
        );

        assert!(
            wait_until(
                || upserted.lock().unwrap().len() >= 2,
                Duration::from_secs(2)
            ),
            "cache should have received an upsert for each fetched aircraft"
        );
        let icao_hexes: Vec<String> = upserted
            .lock()
            .unwrap()
            .iter()
            .map(|a| a.icao_hex.clone())
            .collect();
        assert!(icao_hexes.contains(&"abc123".to_string()));
        assert!(icao_hexes.contains(&"def456".to_string()));
    }

    #[test]
    fn a_failing_cache_does_not_panic_or_prevent_the_snapshot_update() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || Ok(vec![sample_aircraft()]),
        };
        manager.start_polling(
            provider,
            Some(FailingCache),
            0.0,
            0.0,
            50.0,
            0.05,
            PredictionMode::Off,
        );

        assert!(
            wait_until(|| !manager.snapshot().is_empty(), Duration::from_secs(2)),
            "snapshot should still update even though every cache write fails"
        );
        assert_eq!(manager.snapshot()[0].aircraft.icao_hex, "abc123");
    }
}
