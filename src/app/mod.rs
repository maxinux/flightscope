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

/// How old a cached aircraft row can be and still be used as a
/// provider-failure fallback (Story 3.4 code review decision). The cache
/// itself has no eviction policy (Story 3.3) and `get_all_aircraft` returns
/// every row regardless of age, so without this ceiling an aircraft cached
/// weeks ago would be shown as "Stale -- showing cached data" exactly the
/// same as one cached moments ago. 24 hours comfortably outlasts many
/// consecutive failed polls at this app's existing 5-minute minimum refresh
/// cadence (`MIN_REFRESH_INTERVAL_S` in `config.rs`) while still bounding how
/// long genuinely old data keeps being presented as a usable fallback.
const MAX_CACHE_FALLBACK_AGE_SECONDS: f64 = 24.0 * 60.0 * 60.0;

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

/// How `app/` currently sources the published aircraft snapshot (AD-2) --
/// the single value Main List, Compass View, and Aircraft Detail all read
/// to show a persistent stale/offline banner, never inferred locally
/// per-surface (Story 3.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DataSourceStatus {
    /// The most recent poll fetched fresh data from the live provider.
    Live,
    /// The most recent poll's provider fetch failed, but the published
    /// snapshot was refreshed from the local cache instead.
    Stale,
    /// The most recent poll's provider fetch failed and no cached data was
    /// available (or the cache itself failed) -- the published snapshot is
    /// whatever was already there, now definitely stale with no fallback.
    Offline,
}

/// Holds the latest fetched aircraft snapshot behind shared state, and owns
/// the background tokio-driven polling loop that keeps it fresh -- the
/// concrete form of AD-5's "the app layer hands the UI a snapshot (channel
/// or shared state), not a future." Story 1.4 is the first `ui/` consumer,
/// via `snapshot_handle()`.
pub struct AircraftStateManager {
    snapshot: Arc<Mutex<Vec<AircraftWithPrediction>>>,
    data_source_status: Arc<Mutex<DataSourceStatus>>,
}

impl AircraftStateManager {
    pub fn new() -> Self {
        Self {
            snapshot: Arc::new(Mutex::new(Vec::new())),
            // Nothing has been fetched yet -- `Offline` is more honest than
            // `Live` as the pre-first-fetch default.
            data_source_status: Arc::new(Mutex::new(DataSourceStatus::Offline)),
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

    /// The most recently published `DataSourceStatus` (Story 3.4). Same
    /// poison-recovery reasoning as `snapshot()`.
    pub fn data_source_status(&self) -> DataSourceStatus {
        *self
            .data_source_status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A cheap `Arc::clone` of the internal status value, same reasoning as
    /// `snapshot_handle()`.
    pub fn data_source_status_handle(&self) -> Arc<Mutex<DataSourceStatus>> {
        Arc::clone(&self.data_source_status)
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
        let data_source_status = Arc::clone(&self.data_source_status);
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
                            let with_predictions = to_predicted(aircraft, prediction_mode);
                            // Only clones `with_predictions` when a cache is
                            // actually configured, so the no-cache path (the
                            // common case today, since main.rs falls back to
                            // `None` on open failure) pays nothing extra.
                            let to_cache = cache.as_ref().map(|_| with_predictions.clone());
                            // Both locks are acquired together and held for
                            // the whole write -- a concurrent UI read (which
                            // does the same pairing, see `ui/mod.rs`) can
                            // never observe freshly-published aircraft data
                            // paired with the *previous* cycle's status, or
                            // vice versa. Snapshot is locked before status
                            // everywhere in this function, matching order.
                            {
                                let mut snapshot_guard = snapshot
                                    .lock()
                                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                                let mut status_guard = data_source_status
                                    .lock()
                                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                                *snapshot_guard = with_predictions;
                                *status_guard = DataSourceStatus::Live;
                            }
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
                            // Fall back to the cache (AC #4): if it has data
                            // no older than MAX_CACHE_FALLBACK_AGE_SECONDS,
                            // that becomes the new snapshot and the status is
                            // Stale. Otherwise the existing snapshot is left
                            // untouched (never wiped to empty on a failure --
                            // same "don't corrupt on error" precedent Story
                            // 1.3's own provider-error test established) and
                            // the status is Offline.
                            let fallback = match &cache {
                                Some(cache) => match cache.get_all_aircraft() {
                                    Ok(cached) => {
                                        let fresh_enough: Vec<NormalizedAircraft> = cached
                                            .into_iter()
                                            .filter(|aircraft| {
                                                domain::data_age_seconds(aircraft)
                                                    <= MAX_CACHE_FALLBACK_AGE_SECONDS
                                            })
                                            .collect();
                                        (!fresh_enough.is_empty()).then_some(fresh_enough)
                                    }
                                    Err(cache_err) => {
                                        log::warn!("Cache fallback also failed: {cache_err}");
                                        None
                                    }
                                },
                                None => None,
                            };
                            // Same paired-lock reasoning as the success branch above.
                            let mut snapshot_guard = snapshot
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner());
                            let mut status_guard = data_source_status
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner());
                            match fallback {
                                Some(cached) => {
                                    let with_predictions = to_predicted(cached, prediction_mode);
                                    let count = with_predictions.len();
                                    *snapshot_guard = with_predictions;
                                    *status_guard = DataSourceStatus::Stale;
                                    log::info!(
                                        "Falling back to {count} cached aircraft after fetch failure"
                                    );
                                }
                                None => {
                                    *status_guard = DataSourceStatus::Offline;
                                }
                            }
                        }
                    }
                }
            });
        });
    }
}

/// Maps freshly-fetched (or cache-recovered) `NormalizedAircraft` records
/// into the published-snapshot shape, computing a `Prediction` per entry
/// when `prediction_mode` is `Estimated` -- shared by `start_polling`'s
/// success and cache-fallback paths so the exact same projection logic
/// applies regardless of which one produced the raw records (a cached
/// aircraft's last-known state is exactly what `predict` needs; this is
/// not a special case).
fn to_predicted(
    aircraft: Vec<NormalizedAircraft>,
    prediction_mode: PredictionMode,
) -> Vec<AircraftWithPrediction> {
    aircraft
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
        .collect()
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

    /// A provider whose outcome depends on the 0-indexed call number --
    /// unlike `FakeProvider`'s fixed `fn() -> Result<...>` (always returns
    /// the same outcome), this lets a test drive a specific *sequence* of
    /// fetch outcomes across multiple poll cycles on one `start_polling`
    /// run, needed to test transitions (e.g. a previously-populated
    /// snapshot surviving a later failure, or status recovering to `Live`
    /// after an outage) that a single-outcome provider can't reach.
    struct CallCountedProvider {
        calls: Arc<AtomicUsize>,
        outcome_for_call: fn(usize) -> Result<Vec<NormalizedAircraft>, ProviderError>,
    }

    impl AircraftProvider for CallCountedProvider {
        fn name(&self) -> &'static str {
            "call-counted"
        }
        async fn fetch(
            &self,
            _latitude: f64,
            _longitude: f64,
            _radius_km: f64,
        ) -> Result<Vec<NormalizedAircraft>, ProviderError> {
            let call_number = self.calls.fetch_add(1, AtomicOrdering::SeqCst);
            (self.outcome_for_call)(call_number)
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
        fn get_all_aircraft(&self) -> Result<Vec<NormalizedAircraft>, CacheError> {
            Ok(vec![])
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
        fn get_all_aircraft(&self) -> Result<Vec<NormalizedAircraft>, CacheError> {
            Ok(vec![])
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
        fn get_all_aircraft(&self) -> Result<Vec<NormalizedAircraft>, CacheError> {
            Err(CacheError::QueryFailed("simulated failure".to_string()))
        }
    }

    /// A `Cache` pre-seeded with data for `get_all_aircraft` to return --
    /// unlike `RecordingCache` (which only records writes), this is a *read*
    /// double for testing the provider-failure cache-fallback path.
    struct SeededCache {
        aircraft: Vec<NormalizedAircraft>,
    }

    impl Cache for SeededCache {
        fn upsert_aircraft(&self, _aircraft: &NormalizedAircraft) -> Result<(), CacheError> {
            Ok(())
        }
        fn get_aircraft(&self, _icao_hex: &str) -> Result<Option<NormalizedAircraft>, CacheError> {
            Ok(None)
        }
        fn get_all_aircraft(&self) -> Result<Vec<NormalizedAircraft>, CacheError> {
            Ok(self.aircraft.clone())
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

    #[test]
    fn a_successful_fetch_sets_data_source_status_to_live() {
        let manager = AircraftStateManager::new();
        assert_eq!(manager.data_source_status(), DataSourceStatus::Offline);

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
            wait_until(
                || manager.data_source_status() == DataSourceStatus::Live,
                Duration::from_secs(2)
            ),
            "status should become Live after a successful fetch"
        );
    }

    #[test]
    fn a_fetch_failure_with_a_populated_cache_falls_back_to_it_and_sets_stale() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || Err(ProviderError::Unavailable),
        };
        let cache = SeededCache {
            aircraft: vec![sample_aircraft()],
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
            wait_until(|| !manager.snapshot().is_empty(), Duration::from_secs(2)),
            "snapshot should be populated from the cache fallback"
        );
        assert_eq!(manager.snapshot()[0].aircraft.icao_hex, "abc123");
        assert_eq!(manager.data_source_status(), DataSourceStatus::Stale);
    }

    #[test]
    fn a_fetch_failure_with_only_cache_data_older_than_the_max_fallback_age_sets_offline_not_stale()
    {
        let manager = AircraftStateManager::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = FakeProvider {
            calls: Arc::clone(&calls),
            result: || Err(ProviderError::Unavailable),
        };
        let mut too_old = sample_aircraft();
        too_old.data_timestamp = chrono::Utc::now()
            - chrono::Duration::seconds(MAX_CACHE_FALLBACK_AGE_SECONDS as i64 + 1);
        let cache = SeededCache {
            aircraft: vec![too_old],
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
                || calls.load(AtomicOrdering::SeqCst) >= 1,
                Duration::from_secs(2)
            ),
            "fake provider should have been called at least once"
        );
        // Too old to count as usable fallback data -- same as if the cache
        // were empty: snapshot stays untouched, status is Offline, not Stale.
        assert!(manager.snapshot().is_empty());
        assert_eq!(manager.data_source_status(), DataSourceStatus::Offline);
    }

    #[test]
    fn a_fetch_failure_with_no_cache_configured_leaves_the_snapshot_untouched_and_sets_offline() {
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
        assert!(manager.snapshot().is_empty());
        assert_eq!(manager.data_source_status(), DataSourceStatus::Offline);
    }

    #[test]
    fn a_fetch_failure_with_an_erroring_cache_read_leaves_the_snapshot_untouched_and_sets_offline_without_panicking()
     {
        let manager = AircraftStateManager::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = FakeProvider {
            calls: Arc::clone(&calls),
            result: || Err(ProviderError::Unavailable),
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
            wait_until(
                || calls.load(AtomicOrdering::SeqCst) >= 1,
                Duration::from_secs(2)
            ),
            "fake provider should have been called at least once"
        );
        assert!(manager.snapshot().is_empty());
        assert_eq!(manager.data_source_status(), DataSourceStatus::Offline);
    }

    /// A `CallCountedProvider` outcome function shared by the two tests
    /// below: succeeds on the first call, fails on every call after that --
    /// unlike the existing untouched-snapshot tests above (which start from
    /// an already-empty snapshot, so "still empty" proves nothing about the
    /// actual "leave the *existing* snapshot untouched" guarantee), this
    /// gives a real, non-empty prior snapshot for the guarantee to be
    /// meaningfully tested against.
    fn succeed_once_then_fail(
        call_number: usize,
    ) -> Result<Vec<NormalizedAircraft>, ProviderError> {
        if call_number == 0 {
            Ok(vec![sample_aircraft()])
        } else {
            Err(ProviderError::Unavailable)
        }
    }

    #[test]
    fn a_fetch_failure_with_no_cache_configured_leaves_a_previously_populated_snapshot_untouched() {
        let manager = AircraftStateManager::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = CallCountedProvider {
            calls: Arc::clone(&calls),
            outcome_for_call: succeed_once_then_fail,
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
            "first fetch should populate the snapshot"
        );
        assert!(
            wait_until(
                || manager.data_source_status() == DataSourceStatus::Offline,
                Duration::from_secs(2)
            ),
            "a later failing fetch with no cache configured should set status to Offline"
        );
        // The guarantee under test: the snapshot from the first, successful
        // fetch is still there -- not wiped -- even though a subsequent
        // fetch failed with nothing to fall back to.
        assert_eq!(manager.snapshot().len(), 1);
        assert_eq!(manager.snapshot()[0].aircraft.icao_hex, "abc123");
    }

    #[test]
    fn a_fetch_failure_with_an_erroring_cache_read_leaves_a_previously_populated_snapshot_untouched()
     {
        let manager = AircraftStateManager::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = CallCountedProvider {
            calls: Arc::clone(&calls),
            outcome_for_call: succeed_once_then_fail,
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
            "first fetch should populate the snapshot"
        );
        assert!(
            wait_until(
                || manager.data_source_status() == DataSourceStatus::Offline,
                Duration::from_secs(2)
            ),
            "a later failing fetch with an erroring cache should set status to Offline"
        );
        assert_eq!(manager.snapshot().len(), 1);
        assert_eq!(manager.snapshot()[0].aircraft.icao_hex, "abc123");
    }

    #[test]
    fn data_source_status_recovers_to_live_after_a_transient_failure() {
        let manager = AircraftStateManager::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = CallCountedProvider {
            calls: Arc::clone(&calls),
            outcome_for_call: |call_number| {
                if call_number == 1 {
                    Err(ProviderError::Unavailable)
                } else {
                    Ok(vec![sample_aircraft()])
                }
            },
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
                || manager.data_source_status() == DataSourceStatus::Live,
                Duration::from_secs(2)
            ),
            "the first fetch should set status to Live"
        );
        assert!(
            wait_until(
                || manager.data_source_status() == DataSourceStatus::Offline,
                Duration::from_secs(2)
            ),
            "the second, failing fetch (no cache configured) should set status to Offline"
        );
        assert!(
            wait_until(
                || calls.load(AtomicOrdering::SeqCst) >= 3
                    && manager.data_source_status() == DataSourceStatus::Live,
                Duration::from_secs(2)
            ),
            "a third fetch succeeding again should recover status to Live, not stay stuck at Offline"
        );
    }
}
