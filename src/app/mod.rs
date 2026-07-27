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
use crate::ports::{
    AircraftMetadataCache, AircraftMetadataLookup, AircraftProvider, Cache, LocationError,
    LocationSource, LogoLookup, RouteCache, RouteLookup,
};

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

/// How long a cached route stays fresh enough to skip a `RouteLookup` call
/// (Story 6.2, AC #2/#3) -- Story 6.1's own AC #3 text set the direction
/// ("routes for a scheduled-airline callsign rarely change flight-to-flight,
/// so a multi-day cache lifetime is appropriate") but no exact number; 7
/// days is a first-pass judgment call within that "multi-day" framing, the
/// same "no formula specified" honesty this codebase already applies to
/// `domain::visibility_score`/`domain::eta_overhead_minutes`.
const ROUTE_CACHE_TTL_SECONDS: f64 = 7.0 * 24.0 * 60.0 * 60.0;

/// How long cached aircraft metadata (registration/manufacturer/type/owner)
/// stays fresh enough to skip an `AircraftMetadataLookup` call (Story 7.2,
/// mirroring `ROUTE_CACHE_TTL_SECONDS`'s exact reasoning) -- Story 7.1's own
/// AC #3 already set the direction (30 days, since an aircraft's identity
/// changes far less often than its route) and the exact number, unlike
/// `ROUTE_CACHE_TTL_SECONDS`'s own "no formula specified, first-pass
/// judgment call" situation.
const AIRCRAFT_METADATA_CACHE_TTL_SECONDS: f64 = 30.0 * 24.0 * 60.0 * 60.0;

// Re-exported so `ui/` can depend on `app/`'s public API instead of
// reaching into `ports/` directly (AD-1: "ui/ depends only on app/'s public
// state/API -- never directly on adapters/ or ports/").
pub use crate::ports::Location;
// Same reasoning (Story 6.2) -- `ui/fids.rs` needs `Route` to read
// `top_routes`, but must not import it from `ports/` directly.
pub use crate::ports::Route;
// Same reasoning (Story 7.2) -- `ui/detail.rs` needs `AircraftMetadata` to
// read `resolved_metadata`, but must not import it from `ports/` directly.
pub use crate::ports::AircraftMetadata;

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

/// The number of top-ranked aircraft the FIDS view displays and the poll
/// cycle resolves routes for (Story 6.2, AC #1/#2) -- a single named
/// constant, not a magic number repeated in both places, so the two can
/// never silently drift apart.
pub const FIDS_TOP_N: usize = 5;

/// A `NormalizedAircraft` plus its computed distance/bearing/score relative
/// to the observer -- everything a list row needs to render. Lives in `app/`
/// (not `ui/`, where it originated in Story 1.4) because Story 6.2's poll
/// cycle needs to compute "top N by Visibility Score" itself (AC #2) to
/// decide which aircraft to resolve routes for, and `ui/` may never be
/// depended on by `app/` (AD-1: the dependency arrow points the other way).
#[derive(Debug, Clone)]
pub struct RankedAircraft {
    pub aircraft: NormalizedAircraft,
    pub distance_km: f64,
    pub bearing_deg: f64,
    pub visibility_score: f64,
    /// Rendered as a Confidence badge (Story 3.2) by `ui/`'s row renderers
    /// when present.
    pub prediction: Option<Prediction>,
}

/// Filters `snapshot` to aircraft within `detection_radius_km` (AC #1) and
/// sorts descending by Visibility Score (AC #2) -- not raw distance.
///
/// `distance_km`/`bearing_deg` are computed from each entry's *effective*
/// position -- the predicted position when one exists, else the raw fix
/// (AC #2) -- so a delayed feed's displayed position and radius filtering
/// both reflect the projection. `visibility_score` deliberately keeps using
/// the *raw* position (`&entry.aircraft`) unchanged -- AC #7's explicit
/// ranking/display boundary, not an inconsistency.
///
/// Deduplicates by `icao_hex`, keeping the first (i.e. after sorting, the
/// highest-scored) occurrence -- a malformed provider record with a
/// duplicate or empty hex would otherwise collide with another aircraft's
/// row-animation `Id` (both keyed by `icao_hex`), fighting over one
/// animated position.
pub fn ranked_aircraft(
    snapshot: &[AircraftWithPrediction],
    observer_latitude: f64,
    observer_longitude: f64,
    detection_radius_km: f64,
) -> Vec<RankedAircraft> {
    let mut ranked: Vec<RankedAircraft> = snapshot
        .iter()
        .map(|entry| {
            let (effective_latitude, effective_longitude) = entry
                .prediction
                .as_ref()
                .map(|p| (p.predicted_latitude, p.predicted_longitude))
                .unwrap_or((entry.aircraft.latitude, entry.aircraft.longitude));
            let distance_km = domain::distance_km(
                observer_latitude,
                observer_longitude,
                effective_latitude,
                effective_longitude,
            );
            let bearing_deg = domain::bearing_deg(
                observer_latitude,
                observer_longitude,
                effective_latitude,
                effective_longitude,
            );
            let visibility_score = domain::visibility_score(
                &entry.aircraft,
                observer_latitude,
                observer_longitude,
                detection_radius_km,
            );
            RankedAircraft {
                aircraft: entry.aircraft.clone(),
                distance_km,
                bearing_deg,
                visibility_score,
                prediction: entry.prediction.clone(),
            }
        })
        .filter(|ranked| ranked.distance_km <= detection_radius_km)
        .collect();

    ranked.sort_by(|a, b| {
        b.visibility_score
            .partial_cmp(&a.visibility_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut seen_hexes = std::collections::HashSet::with_capacity(ranked.len());
    ranked.retain(|entry| seen_hexes.insert(entry.aircraft.icao_hex.clone()));

    ranked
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

/// The subset of `start_polling`'s parameters that can change live via
/// Settings (Epic 4, Story 4.1, AD-7) without restarting the polling
/// thread. Seeded once by `start_polling`, then re-read from
/// `AircraftStateManager::live_poll_params` at the top of every poll cycle
/// -- see that function's loop body. `Copy` since it's a small, cheaply
/// cloned value snapshot, same reasoning `DataSourceStatus` already uses.
#[derive(Debug, Clone, Copy)]
pub struct LivePollParams {
    pub latitude: f64,
    pub longitude: f64,
    pub observer_altitude_m: Option<f64>,
    pub radius_km: f64,
    pub refresh_interval_s: f64,
    pub prediction_mode: PredictionMode,
}

/// Holds the latest fetched aircraft snapshot behind shared state, and owns
/// the background tokio-driven polling loop that keeps it fresh -- the
/// concrete form of AD-5's "the app layer hands the UI a snapshot (channel
/// or shared state), not a future." Story 1.4 is the first `ui/` consumer,
/// via `snapshot_handle()`. Story 4.1 adds `observer_location` (moved in
/// from being separately owned by `main.rs`) and `live_poll_params` --
/// `app/` needs to be the sole writer of both once Settings can change
/// either live (AD-7), and pairing their updates under one method
/// (`apply_settings_change`) needs them both owned here.
pub struct AircraftStateManager {
    snapshot: Arc<Mutex<Vec<AircraftWithPrediction>>>,
    data_source_status: Arc<Mutex<DataSourceStatus>>,
    observer_location: Arc<Mutex<ObserverLocationState>>,
    live_poll_params: Arc<Mutex<LivePollParams>>,
    /// Resolved routes for the current resolution set, keyed by `icao_hex`
    /// (Story 6.2, AC #2) -- a deliberately *separate*, narrower published
    /// value from `snapshot`, not joined into `AircraftWithPrediction`
    /// itself, so route-lookup traffic stays proportionate to what's
    /// actually displayed rather than attempting a lookup for every aircraft
    /// in the full snapshot. That resolution set is the top `FIDS_TOP_N` by
    /// Visibility Score, plus the currently selected aircraft if it's
    /// outside that set (Story 7.2, AC #1 -- widened from the original
    /// top-N-only scope). Replaced wholesale each poll cycle, not merged --
    /// an aircraft that drops out of the resolution set disappears from
    /// here too.
    top_routes: Arc<Mutex<std::collections::HashMap<String, Route>>>,
    /// Resolved aircraft metadata (registration/manufacturer/type/registered
    /// owner) for the same resolution set `top_routes` covers -- top
    /// `FIDS_TOP_N` by Visibility Score, plus the currently selected
    /// aircraft if it's outside that set (Story 7.2, AC #1). Same
    /// replace-wholesale-each-cycle semantics as `top_routes`.
    resolved_metadata: Arc<Mutex<std::collections::HashMap<String, AircraftMetadata>>>,
    /// Fetched airline logo image bytes (raw, still-encoded PNG), keyed by
    /// airline IATA code -- not `icao_hex` (Story 8.1). A logo is a fact
    /// about the *airline*, not any one aircraft, so many different
    /// aircraft from the same airline share one cached entry here. Unlike
    /// `top_routes`/`resolved_metadata`, this map *accumulates* across poll
    /// cycles rather than being replaced wholesale each cycle -- an
    /// airline's logo doesn't go stale or disappear the way a per-aircraft
    /// route resolution scope does, so once fetched it stays cached for the
    /// life of the process (in-memory only, no SQLite persistence, per this
    /// story's own disclosed AC #5 scope boundary).
    resolved_logos: Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>>,
    /// Fetched *manufacturer* logo image bytes, keyed by the raw
    /// `AircraftMetadata.manufacturer` string (not a normalized key -- the
    /// normalization is `adapters::logos::manufacturer_static`'s own
    /// implementation detail, invisible to callers of this map, same as
    /// `resolved_logos` keying by the raw airline IATA code rather than
    /// anything `avs_io` does internally). Populated only for aircraft with
    /// no resolved airline (private/general-aviation traffic -- the FIDS
    /// board's manufacturer-logo fallback case), and only ever attempted
    /// once per manufacturer per process lifetime, same accumulate-forever
    /// semantics as `resolved_logos`.
    resolved_manufacturer_logos: Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>>,
    /// The ICAO hex of the aircraft currently selected in `ui/`'s Detail
    /// pane, if any (Story 7.2) -- a deliberate, narrow exception to AD-2's
    /// usual "app/ publishes, ui/ reads" direction: this is a signal *from*
    /// `ui/` *to* `app/`, read each poll cycle to widen the route/metadata
    /// resolution set beyond the top `FIDS_TOP_N`. Mirrors `live_poll_params`'s
    /// existing "ui/ writes, app/'s loop reads every cycle" shape exactly --
    /// not a new architectural pattern, a second instance of an already-
    /// accepted one.
    selected_aircraft: Arc<Mutex<Option<String>>>,
    /// Wakes the polling loop's `tokio::select!` the moment
    /// `apply_settings_change` lands, so a shortened `refresh_interval_s`
    /// takes effect on the *next* fetch rather than waiting out however
    /// much of the *previous, longer* interval was already in flight --
    /// `interval.tick().await` alone has no way to be interrupted early by
    /// a value change made while it's already sleeping.
    settings_changed: Arc<tokio::sync::Notify>,
}

impl AircraftStateManager {
    pub fn new() -> Self {
        Self {
            snapshot: Arc::new(Mutex::new(Vec::new())),
            // Nothing has been fetched yet -- `Offline` is more honest than
            // `Live` as the pre-first-fetch default.
            data_source_status: Arc::new(Mutex::new(DataSourceStatus::Offline)),
            observer_location: Arc::new(Mutex::new(ObserverLocationState::Pending)),
            // Placeholder -- `start_polling` overwrites this with the real
            // resolved values before the polling loop's first tick; nothing
            // reads it before that point.
            live_poll_params: Arc::new(Mutex::new(LivePollParams {
                latitude: 0.0,
                longitude: 0.0,
                observer_altitude_m: None,
                radius_km: 0.0,
                refresh_interval_s: 300.0,
                prediction_mode: PredictionMode::Off,
            })),
            top_routes: Arc::new(Mutex::new(std::collections::HashMap::new())),
            resolved_metadata: Arc::new(Mutex::new(std::collections::HashMap::new())),
            resolved_logos: Arc::new(Mutex::new(std::collections::HashMap::new())),
            resolved_manufacturer_logos: Arc::new(Mutex::new(std::collections::HashMap::new())),
            selected_aircraft: Arc::new(Mutex::new(None)),
            settings_changed: Arc::new(tokio::sync::Notify::new()),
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

    /// Resolved routes for the current top `FIDS_TOP_N` aircraft, keyed by
    /// `icao_hex` (Story 6.2). Same poison-recovery reasoning as
    /// `snapshot()`.
    pub fn top_routes(&self) -> std::collections::HashMap<String, Route> {
        self.top_routes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// A cheap `Arc::clone` of the internal `top_routes` value, same
    /// reasoning as `snapshot_handle()`.
    pub fn top_routes_handle(&self) -> Arc<Mutex<std::collections::HashMap<String, Route>>> {
        Arc::clone(&self.top_routes)
    }

    /// Resolved metadata for the current resolution set (Story 7.2). Same
    /// poison-recovery reasoning as `snapshot()`.
    pub fn resolved_metadata(&self) -> std::collections::HashMap<String, AircraftMetadata> {
        self.resolved_metadata
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// A cheap `Arc::clone` of the internal `resolved_metadata` value, same
    /// reasoning as `snapshot_handle()`.
    pub fn resolved_metadata_handle(
        &self,
    ) -> Arc<Mutex<std::collections::HashMap<String, AircraftMetadata>>> {
        Arc::clone(&self.resolved_metadata)
    }

    /// Fetched airline logo bytes, keyed by airline IATA code (Story 8.1).
    /// Same poison-recovery reasoning as `snapshot()`.
    pub fn resolved_logos(&self) -> std::collections::HashMap<String, Vec<u8>> {
        self.resolved_logos
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// A cheap `Arc::clone` of the internal `resolved_logos` value, same
    /// reasoning as `snapshot_handle()`.
    pub fn resolved_logos_handle(&self) -> Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>> {
        Arc::clone(&self.resolved_logos)
    }

    /// Fetched manufacturer logo bytes, keyed by the raw manufacturer
    /// string. Same poison-recovery reasoning as `resolved_logos()`.
    pub fn resolved_manufacturer_logos(&self) -> std::collections::HashMap<String, Vec<u8>> {
        self.resolved_manufacturer_logos
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// A cheap `Arc::clone` of the internal `resolved_manufacturer_logos`
    /// value, same reasoning as `resolved_logos_handle()`.
    pub fn resolved_manufacturer_logos_handle(
        &self,
    ) -> Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>> {
        Arc::clone(&self.resolved_manufacturer_logos)
    }

    /// Sets (or clears) the ICAO hex of the currently-selected aircraft
    /// (Story 7.2) -- called from `ui/mod.rs` whenever selection changes.
    /// Same poison-recovery reasoning as every other setter/getter here.
    pub fn set_selected_aircraft(&self, icao_hex: Option<String>) {
        *self
            .selected_aircraft
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = icao_hex;
        // Review patch: wakes the polling loop immediately, the same
        // `apply_settings_change` precedent -- without this, a selection
        // outside the top `FIDS_TOP_N` could sit unresolved for up to a
        // full `refresh_interval_s` before the next tick happens to fire.
        self.settings_changed.notify_one();
    }

    /// A cheap `Arc::clone` of the internal `selected_aircraft` value --
    /// unlike every other `_handle()` accessor here, this one flows the
    /// *opposite* direction: `ui/` never reads it back, only the polling
    /// loop does, each cycle.
    pub fn selected_aircraft_handle(&self) -> Arc<Mutex<Option<String>>> {
        Arc::clone(&self.selected_aircraft)
    }

    /// The current observer location, as `app/` understands it (Story 4.1
    /// moved this in from being separately owned by `main.rs`, so `app/`
    /// can be the sole writer once Settings can change it live too). Same
    /// poison-recovery reasoning as `snapshot()`.
    pub fn observer_location(&self) -> ObserverLocationState {
        self.observer_location
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// A cheap `Arc::clone` of the internal observer-location value, same
    /// reasoning as `snapshot_handle()`. `main.rs`'s initial FR-4 location
    /// resolution writes here directly (via `resolve_and_start_polling`);
    /// `apply_settings_change` (Story 4.1) is the only other writer.
    pub fn observer_location_handle(&self) -> Arc<Mutex<ObserverLocationState>> {
        Arc::clone(&self.observer_location)
    }

    /// Persists `config` to `path` (Epic 4, Story 4.1; AD-7: "`app/` also
    /// owns whether/when the change is persisted back to the TOML file")
    /// -- a thin wrapper so `ui/settings.rs` never calls `Config::save`
    /// directly itself (AD-1: "`ui/` depends only on `app/`'s public
    /// API"), even though the actual serialization logic stays in
    /// `config.rs`. Logs and does not panic on failure (disk full,
    /// permissions) -- the in-memory settings change (via
    /// `apply_settings_change`) still applies even if the write-back
    /// fails, matching this project's "log and continue, never corrupt
    /// live state over a persistence failure" precedent (cache/provider
    /// failures already follow this).
    pub fn persist_config(&self, config: &crate::config::Config, path: &std::path::Path) {
        if let Err(err) = config.save(path) {
            log::warn!("Failed to persist config to {}: {err}", path.display());
        }
    }

    /// Applies a confirmed Settings change (Epic 4, Story 4.1; AD-7: "the
    /// sole writer... pushes a reload signal to subscribed adapters") --
    /// updates the live polling parameters `start_polling`'s loop re-reads
    /// each tick, and the observer location `ui/` reads for its own
    /// distance/bearing/ETA calculations, together under one call so the
    /// two can never be observed out of sync with each other (same atomic
    /// paired-lock discipline `snapshot`/`data_source_status` already use,
    /// Story 3.4/3.5's own code-review-fixed precedent). This does **not**
    /// re-run the FR-4 location fallback chain -- `params.latitude`/
    /// `longitude` become the new observer position exactly as if they'd
    /// been put in the TOML file to begin with, just without restarting.
    ///
    /// Review patch: callers must only invoke this when a real observer
    /// position already exists (i.e. FR-4 resolution has already
    /// completed) -- `params` always overwrites `observer_location`
    /// unconditionally, so calling this with a placeholder/unresolved
    /// position (e.g. from a Settings commit that doesn't touch location
    /// at all) would silently pin the observer to that placeholder. The
    /// one production call site (`ui/mod.rs`) guards on this already.
    pub fn apply_settings_change(&self, params: LivePollParams) {
        let mut poll_guard = self
            .live_poll_params
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut location_guard = self
            .observer_location
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *poll_guard = params;
        *location_guard = ObserverLocationState::Resolved(Location {
            latitude: params.latitude,
            longitude: params.longitude,
            altitude_m: params.observer_altitude_m,
        });
        drop(poll_guard);
        drop(location_guard);
        // Wakes the polling loop immediately (see `settings_changed`'s own
        // doc comment) -- harmless to call even when `refresh_interval_s`
        // didn't change; the loop just re-checks and goes back to waiting.
        self.settings_changed.notify_one();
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
    ///
    /// `cache`'s bound is `Cache + RouteCache + AircraftMetadataCache`
    /// (Story 6.2, widened again by Story 7.2), not just `Cache` -- `SqliteCache`
    /// already implements all three (Story 6.1/7.1: "the same physical
    /// `cache.db`, just more traits on it"), so the one existing cache value
    /// serves every role without a second connection. `route_lookup`'s bound
    /// is `RouteLookup + AircraftMetadataLookup` for the identical reason --
    /// `AdsbdbSource` already implements both. `route_lookup` (`Option<L>`,
    /// same graceful-degradation precedent as `cache`) gates a per-cycle step
    /// (AC #2, widened by Story 7.2 AC #1): for the top `FIDS_TOP_N` aircraft
    /// by Visibility Score *plus the currently selected aircraft if it's
    /// outside that set*, resolve (from cache if fresh, else via a live
    /// lookup) and publish both their routes to `top_routes` and their
    /// metadata to `resolved_metadata` -- skipped entirely, leaving both
    /// untouched, unless *both* `cache` and `route_lookup` are configured.
    /// Takes `initial_params` as one `LivePollParams` value (Story 4.1
    /// review-anticipated refactor -- this signature used to be 5 loose
    /// positional f64/enum arguments, flagged by Story 3.3's own code
    /// review as a `PollConfig`-style refactor candidate once a story
    /// needed to add more of them; Story 4.1's `LivePollParams` is exactly
    /// that struct, so `start_polling` folds its own initial values into
    /// it too rather than keeping two overlapping parameter lists) instead
    /// of separate arguments -- it's seeded into `live_poll_params` before
    /// the polling loop starts, and the loop re-reads that shared value
    /// every tick afterward rather than closing over these initial values
    /// forever (which is what made no live reload possible before this
    /// story).
    #[allow(clippy::too_many_arguments)] // each parameter is independently justified above (including `manufacturer_logo_lookup`, added alongside `logo_lookup` for the same graceful-degradation reasoning); a params-struct wrapper isn't warranted by this story's scope (same precedent as `ui/fids.rs::render`/`main_list::render`)
    pub fn start_polling<P, C, L, G, M>(
        &self,
        provider: P,
        cache: Option<C>,
        route_lookup: Option<L>,
        logo_lookup: Option<G>,
        manufacturer_logo_lookup: Option<M>,
        initial_params: LivePollParams,
    ) where
        P: AircraftProvider + Send + 'static,
        C: Cache + RouteCache + AircraftMetadataCache + Send + 'static,
        L: RouteLookup + AircraftMetadataLookup + Send + 'static,
        G: LogoLookup + Send + 'static,
        M: LogoLookup + Send + 'static,
    {
        *self
            .live_poll_params
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = initial_params;

        let snapshot = Arc::clone(&self.snapshot);
        let data_source_status = Arc::clone(&self.data_source_status);
        let live_poll_params = Arc::clone(&self.live_poll_params);
        let top_routes = Arc::clone(&self.top_routes);
        let resolved_metadata = Arc::clone(&self.resolved_metadata);
        let resolved_logos = Arc::clone(&self.resolved_logos);
        let resolved_manufacturer_logos = Arc::clone(&self.resolved_manufacturer_logos);
        let selected_aircraft = Arc::clone(&self.selected_aircraft);
        let settings_changed = Arc::clone(&self.settings_changed);
        let initial_refresh_interval_s = initial_params.refresh_interval_s;
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("current-thread tokio runtime should build");
            runtime.block_on(async move {
                let mut current_refresh_interval_s = initial_refresh_interval_s;
                let mut interval =
                    tokio::time::interval(Duration::from_secs_f64(current_refresh_interval_s));
                loop {
                    // `interval.tick().await` alone can't be interrupted by
                    // a settings change that lands while it's already
                    // sleeping out the *previous* (possibly much longer)
                    // period -- racing it against `settings_changed`
                    // (notified by `apply_settings_change`) lets a
                    // shortened `refresh_interval_s` rebuild the interval
                    // and wait out only the *new*, shorter period instead.
                    tokio::select! {
                        _ = interval.tick() => {}
                        _ = settings_changed.notified() => {
                            let params = *live_poll_params
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner());
                            current_refresh_interval_s = params.refresh_interval_s;
                            // Review patch: rebuild the interval to fire
                            // *immediately* on every settings change, not
                            // only when `refresh_interval_s` itself changed
                            // -- AC #2 requires a lat/lon/radius/
                            // prediction_mode-only change to "take effect
                            // immediately," not wait out however much of
                            // the *current* (possibly up to
                            // MAX_REFRESH_INTERVAL_S-long) interval was
                            // already in flight. `interval_at(now, period)`
                            // (not `interval`, whose own construction would
                            // fire *its* first tick immediately too, but
                            // less explicitly) so the very next loop
                            // iteration's `interval.tick()` resolves right
                            // away and performs a real fetch with the
                            // freshly-read `params` below.
                            let period = Duration::from_secs_f64(current_refresh_interval_s);
                            interval =
                                tokio::time::interval_at(tokio::time::Instant::now(), period);
                            continue;
                        }
                    }

                    // Re-read live params fresh every tick -- this is what
                    // makes a Settings-driven change (`apply_settings_change`)
                    // take effect on the *next* fetch without restarting the
                    // thread, rather than the previous behavior of closing
                    // over these values once at spawn time forever.
                    let params = *live_poll_params
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());

                    match provider
                        .fetch(params.latitude, params.longitude, params.radius_km)
                        .await
                    {
                        Ok(aircraft) => {
                            let count = aircraft.len();
                            let with_predictions = to_predicted(aircraft, params.prediction_mode);
                            // Only clones `with_predictions` when a cache is
                            // actually configured, so the no-cache path (the
                            // common case today, since main.rs falls back to
                            // `None` on open failure) pays nothing extra.
                            let to_cache = cache.as_ref().map(|_| with_predictions.clone());
                            // A second, independent clone for the route-
                            // resolution step below (Story 6.2) -- `with_predictions`
                            // itself is moved into `snapshot_guard` just below, so
                            // this must be taken before that move, and only when
                            // both `cache` and `route_lookup` are actually
                            // configured (the step's own gating condition), same
                            // "only clone when it'll actually be used" precedent
                            // `to_cache` itself already established.
                            let for_route_resolution = (cache.is_some() && route_lookup.is_some())
                                .then(|| with_predictions.clone());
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
                            // Story 6.2, AC #2: resolve routes for exactly
                            // the current top `FIDS_TOP_N` aircraft by
                            // Visibility Score -- gated on both `cache`
                            // (doubling as `RouteCache`) and `route_lookup`
                            // being configured; if either is missing, this
                            // is skipped entirely and `top_routes` is left
                            // untouched (same graceful-degradation
                            // precedent `cache: Option<C>` already
                            // established).
                            if let (Some(cache), Some(route_lookup), Some(ranked_snapshot)) =
                                (&cache, &route_lookup, for_route_resolution)
                            {
                                let ranked = ranked_aircraft(
                                    &ranked_snapshot,
                                    params.latitude,
                                    params.longitude,
                                    params.radius_km,
                                );
                                // Story 7.2, AC #1: the resolution set is the
                                // top `FIDS_TOP_N` by Visibility Score, plus
                                // the currently-selected aircraft (read fresh
                                // each cycle) if it's present anywhere in
                                // `ranked` but not already in that top-N
                                // slice. If the selection isn't found in
                                // `ranked` at all (left the detection radius,
                                // or never was in it), there's simply no
                                // aircraft record to key a lookup off of --
                                // not an error, just nothing extra resolved.
                                let selected_hex = selected_aircraft
                                    .lock()
                                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                                    .clone();
                                let mut resolution_set: Vec<&RankedAircraft> =
                                    ranked.iter().take(FIDS_TOP_N).collect();
                                if let Some(hex) = &selected_hex {
                                    let already_included = resolution_set
                                        .iter()
                                        .any(|entry| &entry.aircraft.icao_hex == hex);
                                    if !already_included
                                        && let Some(entry) =
                                            ranked.iter().find(|entry| &entry.aircraft.icao_hex == hex)
                                    {
                                        resolution_set.push(entry);
                                    }
                                }
                                let mut resolved_routes = std::collections::HashMap::new();
                                let mut resolved_metadata_map = std::collections::HashMap::new();
                                for entry in resolution_set {
                                    // Metadata resolution runs unconditionally
                                    // per entry (no callsign dependency,
                                    // unlike the route lookup just below),
                                    // keyed by `icao_hex` instead -- mirrors
                                    // the route logic's exact cache-then-
                                    // lookup-then-cache-again shape.
                                    let cached_metadata = match cache.get_metadata(&entry.aircraft.icao_hex)
                                    {
                                        Ok(cached) => cached,
                                        Err(err) => {
                                            log::warn!(
                                                "Failed to read cached metadata for {}: {err}",
                                                entry.aircraft.icao_hex
                                            );
                                            None
                                        }
                                    };
                                    let now = chrono::Utc::now();
                                    let metadata_fresh_enough =
                                        cached_metadata.as_ref().is_some_and(|(_, cached_at)| {
                                            *cached_at <= now
                                                && (now - *cached_at).num_milliseconds() as f64
                                                    / 1000.0
                                                    < AIRCRAFT_METADATA_CACHE_TTL_SECONDS
                                        });
                                    let metadata = if metadata_fresh_enough {
                                        cached_metadata.map(|(metadata, _)| metadata)
                                    } else {
                                        match route_lookup.lookup_metadata(&entry.aircraft.icao_hex).await
                                        {
                                            Ok(metadata) => {
                                                if let Err(err) = cache
                                                    .upsert_metadata(&entry.aircraft.icao_hex, &metadata)
                                                {
                                                    log::warn!(
                                                        "Failed to cache metadata for {}: {err}",
                                                        entry.aircraft.icao_hex
                                                    );
                                                }
                                                Some(metadata)
                                            }
                                            Err(err) => {
                                                log::debug!(
                                                    "Metadata lookup for {} did not resolve: {err}",
                                                    entry.aircraft.icao_hex
                                                );
                                                cached_metadata.map(|(metadata, _)| metadata)
                                            }
                                        }
                                    };
                                    if let Some(metadata) = metadata {
                                        resolved_metadata_map
                                            .insert(entry.aircraft.icao_hex.clone(), metadata);
                                    }

                                    let Some(callsign) = entry.aircraft.callsign.as_deref() else {
                                        continue;
                                    };
                                    // Review patch: a cache-read failure is
                                    // now logged (matching the aircraft-cache
                                    // fallback path's own `log::warn!` on an
                                    // equivalent read failure) rather than
                                    // silently treated as a cache miss.
                                    let cached = match cache.get_route(callsign) {
                                        Ok(cached) => cached,
                                        Err(err) => {
                                            log::warn!(
                                                "Failed to read cached route for {callsign}: {err}"
                                            );
                                            None
                                        }
                                    };
                                    let now = chrono::Utc::now();
                                    // Review patch: `cached_at <= now` guards
                                    // against a `cached_at` that ends up in
                                    // the future (system clock stepped
                                    // backward after the entry was written)
                                    // -- without it, `now - cached_at` goes
                                    // negative and is always `<
                                    // ROUTE_CACHE_TTL_SECONDS`, treating the
                                    // entry as permanently fresh.
                                    let fresh_enough =
                                        cached.as_ref().is_some_and(|(_, cached_at)| {
                                            *cached_at <= now
                                                && (now - *cached_at).num_milliseconds() as f64
                                                    / 1000.0
                                                    < ROUTE_CACHE_TTL_SECONDS
                                        });
                                    let route = if fresh_enough {
                                        cached.map(|(route, _)| route)
                                    } else {
                                        match route_lookup.lookup_route(callsign).await {
                                            Ok(route) => {
                                                if let Err(err) =
                                                    cache.upsert_route(callsign, &route)
                                                {
                                                    log::warn!(
                                                        "Failed to cache route for {callsign}: {err}"
                                                    );
                                                }
                                                Some(route)
                                            }
                                            Err(err) => {
                                                // `NotFound` is a common,
                                                // expected outcome (Story
                                                // 6.1 AC #2), not worth a
                                                // warning-level log.
                                                log::debug!(
                                                    "Route lookup for {callsign} did not resolve: {err}"
                                                );
                                                // Review patch: fall back to
                                                // the stale cached route (if
                                                // any) rather than discarding
                                                // it outright -- same
                                                // "degrade to stale data on
                                                // failure" precedent the
                                                // aircraft-cache fallback path
                                                // already established via
                                                // MAX_CACHE_FALLBACK_AGE_SECONDS.
                                                cached.map(|(route, _)| route)
                                            }
                                        }
                                    };
                                    if let Some(route) = route {
                                        resolved_routes
                                            .insert(entry.aircraft.icao_hex.clone(), route);
                                    }
                                }
                                // Review patch: both maps are committed
                                // under one shared critical section (both
                                // locks acquired before either is released)
                                // -- otherwise a concurrent UI read could
                                // pair this cycle's `top_routes` with the
                                // *previous* cycle's `resolved_metadata`, or
                                // vice versa, the same "never observe one
                                // fresh value paired with a stale one"
                                // concern `snapshot`/`data_source_status`
                                // already guard against (see `ui/mod.rs`).
                                {
                                    let mut top_routes_guard = top_routes
                                        .lock()
                                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                                    let mut resolved_metadata_guard = resolved_metadata
                                        .lock()
                                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                                    *top_routes_guard = resolved_routes.clone();
                                    // Cloned (not moved) -- the manufacturer
                                    // logo resolution step below still needs
                                    // `resolved_metadata_map` after this
                                    // critical section closes.
                                    *resolved_metadata_guard = resolved_metadata_map.clone();
                                }

                                // Story 8.1: resolve airline logos for any
                                // newly-seen airline IATA code among this
                                // cycle's resolved routes. Deliberately a
                                // separate step (not folded into the
                                // route/metadata loop above, and committed
                                // via its own lock, not the paired critical
                                // section above) -- `resolved_logos` is keyed
                                // by airline code (not `icao_hex`, many
                                // aircraft share one airline's logo) and
                                // *accumulates* across cycles rather than
                                // being replaced wholesale each cycle, unlike
                                // `top_routes`/`resolved_metadata`; the
                                // same-cycle-consistency concern that pairing
                                // solves doesn't apply to a monotonically-
                                // growing cache. Gated on `logo_lookup` being
                                // configured (same graceful-degradation
                                // precedent as `cache`/`route_lookup`
                                // themselves); a failed lookup for one
                                // airline is logged and skipped, never
                                // blocking route/metadata resolution for the
                                // same cycle.
                                if let Some(logo_lookup) = &logo_lookup {
                                    let already_cached: std::collections::HashSet<String> =
                                        resolved_logos
                                            .lock()
                                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                                            .keys()
                                            .cloned()
                                            .collect();
                                    let mut newly_fetched = std::collections::HashMap::new();
                                    // Review patch: tracks every airline
                                    // code *attempted* this cycle, not just
                                    // the ones that succeeded -- without
                                    // this, a code that fails on the first
                                    // aircraft (e.g. a transient network
                                    // error) would be retried once per
                                    // *other* aircraft sharing that same
                                    // airline later in this same loop,
                                    // since `newly_fetched` alone only
                                    // records successes.
                                    let mut attempted_this_cycle = std::collections::HashSet::new();
                                    for route in resolved_routes.values() {
                                        let Some(iata) = &route.airline_iata else {
                                            continue;
                                        };
                                        if already_cached.contains(iata)
                                            || !attempted_this_cycle.insert(iata.clone())
                                        {
                                            continue;
                                        }
                                        match logo_lookup.lookup_logo(iata).await {
                                            Ok(bytes) => {
                                                newly_fetched.insert(iata.clone(), bytes);
                                            }
                                            Err(err) => {
                                                log::debug!(
                                                    "Logo lookup for airline {iata} did not resolve: {err}"
                                                );
                                            }
                                        }
                                    }
                                    if !newly_fetched.is_empty() {
                                        resolved_logos
                                            .lock()
                                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                                            .extend(newly_fetched);
                                    }
                                }

                                // Manufacturer logo resolution: the FIDS
                                // board's fallback for aircraft with no
                                // resolved commercial airline (no route at
                                // all, or a route whose `airline_iata` is
                                // `None`) -- private/general-aviation
                                // traffic. Same shape as the airline logo
                                // block just above (accumulate-forever
                                // cache, gated on being configured, one
                                // lookup attempt per manufacturer per cycle,
                                // failures logged and skipped never blocking
                                // anything else), just keyed by the raw
                                // manufacturer string instead of an airline
                                // IATA code, and restricted to aircraft that
                                // don't already have an airline to show a
                                // logo for.
                                if let Some(manufacturer_logo_lookup) = &manufacturer_logo_lookup {
                                    let already_cached: std::collections::HashSet<String> =
                                        resolved_manufacturer_logos
                                            .lock()
                                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                                            .keys()
                                            .cloned()
                                            .collect();
                                    let mut newly_fetched = std::collections::HashMap::new();
                                    let mut attempted_this_cycle = std::collections::HashSet::new();
                                    for (icao_hex, metadata) in &resolved_metadata_map {
                                        let has_airline = resolved_routes
                                            .get(icao_hex)
                                            .is_some_and(|route| route.airline_iata.is_some());
                                        if has_airline {
                                            continue;
                                        }
                                        let Some(manufacturer) = metadata
                                            .manufacturer
                                            .as_deref()
                                            .filter(|m| !m.is_empty())
                                        else {
                                            continue;
                                        };
                                        if already_cached.contains(manufacturer)
                                            || !attempted_this_cycle.insert(manufacturer.to_string())
                                        {
                                            continue;
                                        }
                                        match manufacturer_logo_lookup.lookup_logo(manufacturer).await
                                        {
                                            Ok(bytes) => {
                                                newly_fetched.insert(manufacturer.to_string(), bytes);
                                            }
                                            Err(err) => {
                                                log::debug!(
                                                    "Manufacturer logo lookup for {manufacturer} did not resolve: {err}"
                                                );
                                            }
                                        }
                                    }
                                    if !newly_fetched.is_empty() {
                                        resolved_manufacturer_logos
                                            .lock()
                                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                                            .extend(newly_fetched);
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
                                    let with_predictions =
                                        to_predicted(cached, params.prediction_mode);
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

    fn ranked_sample_aircraft(icao_hex: &str, latitude: f64, longitude: f64) -> NormalizedAircraft {
        NormalizedAircraft {
            icao_hex: icao_hex.to_string(),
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
            altitude_ft: Some(10_000.0),
            ground_speed_kt: None,
            vertical_speed_fpm: None,
            heading_deg: None,
            squawk: None,
            category: None,
            data_timestamp: chrono::Utc::now(),
        }
    }

    /// Wraps a `NormalizedAircraft` as an unpredicted snapshot entry --
    /// most `ranked_aircraft` tests don't care about prediction, hence this
    /// always-`None` convenience.
    fn entry(aircraft: NormalizedAircraft) -> AircraftWithPrediction {
        AircraftWithPrediction {
            aircraft,
            prediction: None,
        }
    }

    fn entry_with_prediction(
        aircraft: NormalizedAircraft,
        prediction: Prediction,
    ) -> AircraftWithPrediction {
        AircraftWithPrediction {
            aircraft,
            prediction: Some(prediction),
        }
    }

    #[test]
    fn empty_snapshot_returns_empty() {
        let ranked = ranked_aircraft(&[], 0.0, 0.0, 50.0);
        assert!(ranked.is_empty());
    }

    #[test]
    fn filters_out_aircraft_beyond_detection_radius() {
        // ~1.1 degrees latitude is ~122km -- well past a 50km radius.
        let snapshot = vec![
            entry(ranked_sample_aircraft("near", 0.05, 0.0)), // ~5.5km, within radius
            entry(ranked_sample_aircraft("far", 1.1, 0.0)),   // ~122km, outside radius
        ];
        let ranked = ranked_aircraft(&snapshot, 0.0, 0.0, 50.0);
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].aircraft.icao_hex, "near");
    }

    #[test]
    fn sorts_descending_by_visibility_score() {
        let snapshot = vec![
            entry(NormalizedAircraft {
                altitude_ft: Some(900.0), // low -> low score
                ..ranked_sample_aircraft("low", 0.05, 0.0)
            }),
            entry(NormalizedAircraft {
                altitude_ft: Some(30_000.0), // high -> high score
                ..ranked_sample_aircraft("high", 0.05, 0.0)
            }),
        ];
        let ranked = ranked_aircraft(&snapshot, 0.0, 0.0, 50.0);
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].aircraft.icao_hex, "high");
        assert_eq!(ranked[1].aircraft.icao_hex, "low");
    }

    #[test]
    fn each_entry_carries_its_computed_distance_and_bearing() {
        let snapshot = vec![entry(ranked_sample_aircraft("abc123", 1.0, 0.0))];
        let ranked = ranked_aircraft(&snapshot, 0.0, 0.0, 200.0);
        assert_eq!(ranked.len(), 1);
        assert!((ranked[0].distance_km - 111.19).abs() < 0.1);
        assert!(ranked[0].bearing_deg.abs() < 0.01, "due north");
    }

    #[test]
    fn duplicate_icao_hex_is_deduplicated_keeping_the_highest_score() {
        let snapshot = vec![
            entry(NormalizedAircraft {
                altitude_ft: Some(900.0), // low -> low score
                ..ranked_sample_aircraft("dupe", 0.05, 0.0)
            }),
            entry(NormalizedAircraft {
                altitude_ft: Some(30_000.0), // high -> high score
                ..ranked_sample_aircraft("dupe", 0.05, 0.0)
            }),
        ];
        let ranked = ranked_aircraft(&snapshot, 0.0, 0.0, 50.0);
        assert_eq!(
            ranked.len(),
            1,
            "duplicate icao_hex should collapse to one row"
        );
        assert_eq!(
            ranked[0].aircraft.altitude_ft,
            Some(30_000.0),
            "the higher-scored duplicate should survive"
        );
    }

    #[test]
    fn a_prediction_determines_the_effective_distance_and_bearing_used_for_ranking() {
        // Raw fix is due north at ~11km (well within a 50km radius), but the
        // projected position is due east and just past the radius -- if
        // `ranked_aircraft` used the raw position for distance/bearing (a
        // regression back to pre-Story-3.1 behavior), this would incorrectly
        // survive the radius filter and show a "due north" bearing. AC #2:
        // the *effective* (predicted) position must drive both.
        let raw = ranked_sample_aircraft("predicted", 0.1, 0.0); // ~11km due north
        let prediction = Prediction {
            predicted_latitude: 0.0,
            predicted_longitude: 0.5, // ~55km due east -- past the radius
            confidence: domain::PredictionConfidence::High,
        };
        let snapshot = vec![entry_with_prediction(raw, prediction)];

        let ranked = ranked_aircraft(&snapshot, 0.0, 0.0, 50.0);
        assert!(
            ranked.is_empty(),
            "predicted position is past the radius, raw position is not -- \
             the predicted position must be what's filtered on"
        );

        let ranked_wide = ranked_aircraft(&snapshot, 0.0, 0.0, 200.0);
        assert_eq!(ranked_wide.len(), 1);
        assert!(
            (ranked_wide[0].bearing_deg - 90.0).abs() < 1.0,
            "expected due east (predicted), got {}",
            ranked_wide[0].bearing_deg
        );
    }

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

    /// A provider that records the `(latitude, longitude, radius_km)` it
    /// was actually called with on every `fetch` -- unlike every provider
    /// double above (which only count calls or return a fixed/sequenced
    /// outcome), this is needed to prove `apply_settings_change`'s new
    /// coordinates/radius are genuinely read on the *next* fetch, not just
    /// that a fetch happened at all.
    struct ArgRecordingProvider {
        calls: Arc<Mutex<Vec<(f64, f64, f64)>>>,
    }

    impl AircraftProvider for ArgRecordingProvider {
        fn name(&self) -> &'static str {
            "arg-recording"
        }
        async fn fetch(
            &self,
            latitude: f64,
            longitude: f64,
            radius_km: f64,
        ) -> Result<Vec<NormalizedAircraft>, ProviderError> {
            self.calls
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((latitude, longitude, radius_km));
            Ok(vec![sample_aircraft()])
        }
    }

    use crate::ports::{
        AircraftMetadataCacheError, AircraftMetadataLookupError, CacheError, LogoLookupError,
        RouteCacheError, RouteLookupError,
    };

    /// A `RouteLookup` that always returns `NotFound` -- for tests that
    /// aren't about route behavior and shouldn't need a real one, same
    /// "neutral double" role `NoOpCache` plays for `Cache`.
    struct NoOpRouteLookup;

    impl RouteLookup for NoOpRouteLookup {
        fn name(&self) -> &'static str {
            "noop"
        }
        async fn lookup_route(&self, _callsign: &str) -> Result<Route, RouteLookupError> {
            Err(RouteLookupError::NotFound)
        }
    }

    // Trivial `AircraftMetadataLookup` impl purely to satisfy `start_polling`'s
    // widened `L: RouteLookup + AircraftMetadataLookup` bound (Story 7.2) --
    // this double is never used in a metadata-behavior test.
    impl AircraftMetadataLookup for NoOpRouteLookup {
        fn name(&self) -> &'static str {
            "noop"
        }
        async fn lookup_metadata(
            &self,
            _icao_hex: &str,
        ) -> Result<AircraftMetadata, AircraftMetadataLookupError> {
            Err(AircraftMetadataLookupError::NotFound)
        }
    }

    /// A `LogoLookup` that always fails to resolve -- for tests that aren't
    /// about logo behavior and shouldn't need a real one (Story 8.1, same
    /// "trivial always-fails double" precedent as `NoOpRouteLookup`).
    struct NoOpLogoLookup;

    impl LogoLookup for NoOpLogoLookup {
        fn name(&self) -> &'static str {
            "noop"
        }
        async fn lookup_logo(&self, _airline_iata: &str) -> Result<Vec<u8>, LogoLookupError> {
            Err(LogoLookupError::Unavailable)
        }
    }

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

    // Trivial `RouteCache` impl purely to satisfy `start_polling`'s widened
    // `C: Cache + RouteCache` bound (Story 6.2) -- this double is never
    // used in a route-behavior test.
    impl RouteCache for NoOpCache {
        fn upsert_route(&self, _callsign: &str, _route: &Route) -> Result<(), RouteCacheError> {
            Ok(())
        }
        fn get_route(
            &self,
            _callsign: &str,
        ) -> Result<Option<(Route, chrono::DateTime<chrono::Utc>)>, RouteCacheError> {
            Ok(None)
        }
    }

    // Trivial `AircraftMetadataCache` impl purely to satisfy `start_polling`'s
    // widened `C: Cache + RouteCache + AircraftMetadataCache` bound (Story
    // 7.2) -- this double is never used in a metadata-behavior test.
    impl AircraftMetadataCache for NoOpCache {
        fn upsert_metadata(
            &self,
            _icao_hex: &str,
            _metadata: &AircraftMetadata,
        ) -> Result<(), AircraftMetadataCacheError> {
            Ok(())
        }
        fn get_metadata(
            &self,
            _icao_hex: &str,
        ) -> Result<
            Option<(AircraftMetadata, chrono::DateTime<chrono::Utc>)>,
            AircraftMetadataCacheError,
        > {
            Ok(None)
        }
    }

    /// A `Cache` that records every `upsert_aircraft`/`upsert_route` call's
    /// argument, mirroring `FakeProvider`'s own `calls: Arc<AtomicUsize>`
    /// counting precedent, but recording the actual data instead of just a
    /// count.
    struct RecordingCache {
        upserted: Arc<Mutex<Vec<NormalizedAircraft>>>,
        upserted_routes: Arc<Mutex<Vec<(String, Route)>>>,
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

    impl RouteCache for RecordingCache {
        fn upsert_route(&self, callsign: &str, route: &Route) -> Result<(), RouteCacheError> {
            self.upserted_routes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((callsign.to_string(), route.clone()));
            Ok(())
        }
        fn get_route(
            &self,
            _callsign: &str,
        ) -> Result<Option<(Route, chrono::DateTime<chrono::Utc>)>, RouteCacheError> {
            Ok(None)
        }
    }

    // Trivial `AircraftMetadataCache` impl purely to satisfy `start_polling`'s
    // widened bound (Story 7.2) -- this double is never used in a
    // metadata-behavior test.
    impl AircraftMetadataCache for RecordingCache {
        fn upsert_metadata(
            &self,
            _icao_hex: &str,
            _metadata: &AircraftMetadata,
        ) -> Result<(), AircraftMetadataCacheError> {
            Ok(())
        }
        fn get_metadata(
            &self,
            _icao_hex: &str,
        ) -> Result<
            Option<(AircraftMetadata, chrono::DateTime<chrono::Utc>)>,
            AircraftMetadataCacheError,
        > {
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
        fn get_all_aircraft(&self) -> Result<Vec<NormalizedAircraft>, CacheError> {
            Err(CacheError::QueryFailed("simulated failure".to_string()))
        }
    }

    impl RouteCache for FailingCache {
        fn upsert_route(&self, _callsign: &str, _route: &Route) -> Result<(), RouteCacheError> {
            Err(RouteCacheError::QueryFailed(
                "simulated failure".to_string(),
            ))
        }
        fn get_route(
            &self,
            _callsign: &str,
        ) -> Result<Option<(Route, chrono::DateTime<chrono::Utc>)>, RouteCacheError> {
            Err(RouteCacheError::QueryFailed(
                "simulated failure".to_string(),
            ))
        }
    }

    impl AircraftMetadataCache for FailingCache {
        fn upsert_metadata(
            &self,
            _icao_hex: &str,
            _metadata: &AircraftMetadata,
        ) -> Result<(), AircraftMetadataCacheError> {
            Err(AircraftMetadataCacheError::QueryFailed(
                "simulated failure".to_string(),
            ))
        }
        fn get_metadata(
            &self,
            _icao_hex: &str,
        ) -> Result<
            Option<(AircraftMetadata, chrono::DateTime<chrono::Utc>)>,
            AircraftMetadataCacheError,
        > {
            Err(AircraftMetadataCacheError::QueryFailed(
                "simulated failure".to_string(),
            ))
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

    impl RouteCache for SeededCache {
        fn upsert_route(&self, _callsign: &str, _route: &Route) -> Result<(), RouteCacheError> {
            Ok(())
        }
        fn get_route(
            &self,
            _callsign: &str,
        ) -> Result<Option<(Route, chrono::DateTime<chrono::Utc>)>, RouteCacheError> {
            Ok(None)
        }
    }

    impl AircraftMetadataCache for SeededCache {
        fn upsert_metadata(
            &self,
            _icao_hex: &str,
            _metadata: &AircraftMetadata,
        ) -> Result<(), AircraftMetadataCacheError> {
            Ok(())
        }
        fn get_metadata(
            &self,
            _icao_hex: &str,
        ) -> Result<
            Option<(AircraftMetadata, chrono::DateTime<chrono::Utc>)>,
            AircraftMetadataCacheError,
        > {
            Ok(None)
        }
    }

    /// Every existing `start_polling` test uses the same
    /// latitude/longitude/radius/refresh-interval (0.0, 0.0, 50.0, 0.05s --
    /// fast enough for `wait_until`'s 2s budget), only `prediction_mode`
    /// ever varies -- this is the one knob callers below actually need.
    fn test_params(prediction_mode: PredictionMode) -> LivePollParams {
        LivePollParams {
            latitude: 0.0,
            longitude: 0.0,
            observer_altitude_m: None,
            radius_km: 50.0,
            refresh_interval_s: 0.05,
            prediction_mode,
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
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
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
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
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
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Estimated),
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
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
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
            upserted_routes: Arc::new(Mutex::new(Vec::new())),
        };
        manager.start_polling(
            provider,
            Some(cache),
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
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
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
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
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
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
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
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
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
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
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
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
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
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
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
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
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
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
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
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

    #[test]
    fn apply_settings_change_updates_the_next_fetchs_coordinates_and_radius() {
        let manager = AircraftStateManager::new();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let provider = ArgRecordingProvider {
            calls: Arc::clone(&calls),
        };
        manager.start_polling(
            provider,
            Option::<NoOpCache>::None,
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            LivePollParams {
                latitude: 1.0,
                longitude: 2.0,
                observer_altitude_m: None,
                radius_km: 10.0,
                refresh_interval_s: 0.05,
                prediction_mode: PredictionMode::Off,
            },
        );

        assert!(
            wait_until(|| !calls.lock().unwrap().is_empty(), Duration::from_secs(2)),
            "first fetch should happen with the initial params"
        );
        assert_eq!(calls.lock().unwrap()[0], (1.0, 2.0, 10.0));

        manager.apply_settings_change(LivePollParams {
            latitude: 5.0,
            longitude: 6.0,
            observer_altitude_m: None,
            radius_km: 20.0,
            refresh_interval_s: 0.05,
            prediction_mode: PredictionMode::Off,
        });

        assert!(
            wait_until(|| calls.lock().unwrap().len() >= 2, Duration::from_secs(2)),
            "a second fetch should happen after the settings change"
        );
        let last_call = *calls.lock().unwrap().last().unwrap();
        assert_eq!(
            last_call,
            (5.0, 6.0, 20.0),
            "the next fetch after apply_settings_change should use the new coordinates/radius, not the ones already in flight"
        );
    }

    #[test]
    fn apply_settings_change_updates_prediction_mode_for_the_next_fetch() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || Ok(vec![sample_aircraft_with_speed_and_heading()]),
        };
        manager.start_polling(
            provider,
            Option::<NoOpCache>::None,
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(|| !manager.snapshot().is_empty(), Duration::from_secs(2)),
            "first fetch should populate the snapshot"
        );
        assert!(
            manager.snapshot()[0].prediction.is_none(),
            "Off mode should not attach a prediction"
        );

        manager.apply_settings_change(test_params(PredictionMode::Estimated));

        assert!(
            wait_until(
                || manager
                    .snapshot()
                    .first()
                    .is_some_and(|entry| entry.prediction.is_some()),
                Duration::from_secs(2)
            ),
            "the next fetch after switching to Estimated mode should attach a prediction"
        );
    }

    #[test]
    fn apply_settings_change_shortens_the_refresh_interval_without_waiting_out_the_old_period() {
        let manager = AircraftStateManager::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = FakeProvider {
            calls: Arc::clone(&calls),
            result: || Ok(vec![sample_aircraft()]),
        };
        // A long initial interval -- if a settings-driven shortened
        // interval didn't take effect until the old one finished, this
        // test would time out waiting on a second fetch stuck behind a 30s
        // wait.
        manager.start_polling(
            provider,
            Option::<NoOpCache>::None,
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            LivePollParams {
                latitude: 0.0,
                longitude: 0.0,
                observer_altitude_m: None,
                radius_km: 50.0,
                refresh_interval_s: 30.0,
                prediction_mode: PredictionMode::Off,
            },
        );

        assert!(
            wait_until(
                || calls.load(AtomicOrdering::SeqCst) >= 1,
                Duration::from_secs(2)
            ),
            "first fetch should happen quickly (a fresh interval's first tick fires immediately)"
        );

        manager.apply_settings_change(LivePollParams {
            latitude: 0.0,
            longitude: 0.0,
            observer_altitude_m: None,
            radius_km: 50.0,
            refresh_interval_s: 0.05,
            prediction_mode: PredictionMode::Off,
        });

        assert!(
            wait_until(
                || calls.load(AtomicOrdering::SeqCst) >= 2,
                Duration::from_secs(2)
            ),
            "a shortened refresh interval should produce a second fetch well within 2s, not wait out the original 30s period"
        );
    }

    #[test]
    fn apply_settings_change_takes_effect_immediately_even_when_refresh_interval_is_unchanged() {
        // Review patch: a lat/lon/radius/prediction_mode-only change (the
        // refresh interval stays the same) must also produce an immediate
        // fetch, not wait out however much of the *current*, long-running
        // interval is already in flight -- AC #2's "takes effect
        // immediately" applies to every live-reload-relevant field, not
        // just refresh_interval_s.
        let manager = AircraftStateManager::new();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let provider = ArgRecordingProvider {
            calls: Arc::clone(&calls),
        };
        manager.start_polling(
            provider,
            Option::<NoOpCache>::None,
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            LivePollParams {
                latitude: 1.0,
                longitude: 2.0,
                observer_altitude_m: None,
                radius_km: 10.0,
                refresh_interval_s: 30.0,
                prediction_mode: PredictionMode::Off,
            },
        );

        assert!(
            wait_until(|| !calls.lock().unwrap().is_empty(), Duration::from_secs(2)),
            "first fetch should happen quickly (a fresh interval's first tick fires immediately)"
        );

        // Same 30s refresh_interval_s -- only the coordinates change.
        manager.apply_settings_change(LivePollParams {
            latitude: 9.0,
            longitude: 10.0,
            observer_altitude_m: None,
            radius_km: 10.0,
            refresh_interval_s: 30.0,
            prediction_mode: PredictionMode::Off,
        });

        assert!(
            wait_until(|| calls.lock().unwrap().len() >= 2, Duration::from_secs(2)),
            "a lat/lon-only change should produce a second fetch well within 2s, not wait out the original 30s period"
        );
        let last_call = *calls.lock().unwrap().last().unwrap();
        assert_eq!(last_call, (9.0, 10.0, 10.0));
    }

    // -- Story 6.2: route-resolution step tests --

    fn sample_route() -> Route {
        Route {
            origin_icao: "PANC".to_string(),
            origin_iata: Some("ANC".to_string()),
            origin_name: "Ted Stevens Anchorage International Airport".to_string(),
            destination_icao: "KORD".to_string(),
            destination_iata: Some("ORD".to_string()),
            destination_name: "Chicago O'Hare International Airport".to_string(),
            airline_name: Some("United Airlines".to_string()),
            airline_iata: Some("UA".to_string()),
            airline_icao: Some("UAL".to_string()),
        }
    }

    fn sample_metadata() -> AircraftMetadata {
        AircraftMetadata {
            registration: "N12345".to_string(),
            type_description: Some("A330 202".to_string()),
            icao_type: Some("A332".to_string()),
            manufacturer: Some("Airbus".to_string()),
            registered_owner: Some("Sample Airlines".to_string()),
            photo_url: None,
        }
    }

    fn sample_aircraft_with_optional_callsign(
        icao_hex: &str,
        callsign: Option<&str>,
    ) -> NormalizedAircraft {
        let mut aircraft = sample_aircraft();
        aircraft.icao_hex = icao_hex.to_string();
        aircraft.callsign = callsign.map(|s| s.to_string());
        // `sample_aircraft()`'s own fixed (1.0, 2.0) is ~248km from
        // `test_params`'s (0.0, 0.0) observer -- well past its 50km radius,
        // so `ranked_aircraft` (unlike the raw, unfiltered `snapshot`) would
        // filter it out entirely. ~5.5km keeps it within radius, matching
        // `ui/main_list.rs`'s own test convention for the same reason.
        aircraft.latitude = 0.05;
        aircraft.longitude = 0.0;
        aircraft
    }

    /// A `RouteLookup` that records every callsign it was asked to look up,
    /// and answers via a configurable, non-capturing `fn` pointer -- same
    /// "record calls, configurable fixed result" shape `FakeProvider`
    /// already established for `AircraftProvider`.
    struct FakeRouteLookup {
        queried: Arc<Mutex<Vec<String>>>,
        result: fn(&str) -> Result<Route, RouteLookupError>,
        /// Same "record calls, configurable fixed result" shape as
        /// `queried`/`result`, but for `AircraftMetadataLookup` (Story 7.2)
        /// -- keyed by `icao_hex`, not callsign.
        metadata_queried: Arc<Mutex<Vec<String>>>,
        metadata_result: fn(&str) -> Result<AircraftMetadata, AircraftMetadataLookupError>,
    }

    impl RouteLookup for FakeRouteLookup {
        fn name(&self) -> &'static str {
            "fake"
        }
        async fn lookup_route(&self, callsign: &str) -> Result<Route, RouteLookupError> {
            self.queried
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(callsign.to_string());
            (self.result)(callsign)
        }
    }

    impl AircraftMetadataLookup for FakeRouteLookup {
        fn name(&self) -> &'static str {
            "fake"
        }
        async fn lookup_metadata(
            &self,
            icao_hex: &str,
        ) -> Result<AircraftMetadata, AircraftMetadataLookupError> {
            self.metadata_queried
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(icao_hex.to_string());
            (self.metadata_result)(icao_hex)
        }
    }

    /// A `RouteLookup` that panics if ever called -- mirrors this file's
    /// own `PanicsIfCalled` (for `LocationSource`) used the same way: prove
    /// a code path is *not* reachable. Unlike `PanicsIfCalled` (called
    /// synchronously on the test's own thread, so a panic there directly
    /// fails the test), this runs on `start_polling`'s spawned background
    /// thread -- a panic there kills that thread silently rather than
    /// failing the test directly, so tests using this double instead assert
    /// on the *expected*, cache-hit-only outcome (e.g. `top_routes` getting
    /// populated); if the lookup path were wrongly taken, the panic would
    /// kill the polling thread before `top_routes` is ever set, and the
    /// assertion would time out and fail instead.
    struct PanicsIfLookupCalled;

    impl RouteLookup for PanicsIfLookupCalled {
        fn name(&self) -> &'static str {
            "panics_if_called"
        }
        async fn lookup_route(&self, _callsign: &str) -> Result<Route, RouteLookupError> {
            panic!("route_lookup should not be called when a fresh cache entry exists");
        }
    }

    // Trivial, non-panicking `AircraftMetadataLookup` impl -- this double's
    // panic-on-call guarantee is specifically about *route* resolution
    // (its own doc comment), and tests using it pair it with a
    // `RouteAwareCache` that seeds only routes, not metadata. Metadata
    // resolution runs unconditionally per resolution-set entry (Story 7.2),
    // so it would always miss that cache and reach this double; making the
    // metadata side panic too would break every existing route-only test
    // using this double, not just prove an unrelated code path unreachable.
    impl AircraftMetadataLookup for PanicsIfLookupCalled {
        fn name(&self) -> &'static str {
            "panics_if_called"
        }
        async fn lookup_metadata(
            &self,
            _icao_hex: &str,
        ) -> Result<AircraftMetadata, AircraftMetadataLookupError> {
            Err(AircraftMetadataLookupError::NotFound)
        }
    }

    /// A `Cache`+`RouteCache` double whose `get_route` returns pre-seeded
    /// per-callsign entries (or `None`), and records every `upsert_route`
    /// call -- for testing the route-resolution step's TTL/cache-hit/
    /// cache-miss branches. Aircraft-cache methods are no-ops; never used in
    /// an aircraft-cache-behavior test.
    struct RouteAwareCache {
        seeded: Mutex<std::collections::HashMap<String, (Route, chrono::DateTime<chrono::Utc>)>>,
        upserted_routes: Arc<Mutex<Vec<(String, Route)>>>,
    }

    impl RouteAwareCache {
        fn empty() -> Self {
            Self {
                seeded: Mutex::new(std::collections::HashMap::new()),
                upserted_routes: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl Cache for RouteAwareCache {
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

    impl RouteCache for RouteAwareCache {
        fn upsert_route(&self, callsign: &str, route: &Route) -> Result<(), RouteCacheError> {
            self.upserted_routes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((callsign.to_string(), route.clone()));
            Ok(())
        }
        fn get_route(
            &self,
            callsign: &str,
        ) -> Result<Option<(Route, chrono::DateTime<chrono::Utc>)>, RouteCacheError> {
            Ok(self
                .seeded
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .get(callsign)
                .cloned())
        }
    }

    // Trivial `AircraftMetadataCache` impl purely to satisfy `start_polling`'s
    // widened bound (Story 7.2) -- no route-behavior test using this double
    // seeds or asserts on metadata.
    impl AircraftMetadataCache for RouteAwareCache {
        fn upsert_metadata(
            &self,
            _icao_hex: &str,
            _metadata: &AircraftMetadata,
        ) -> Result<(), AircraftMetadataCacheError> {
            Ok(())
        }
        fn get_metadata(
            &self,
            _icao_hex: &str,
        ) -> Result<
            Option<(AircraftMetadata, chrono::DateTime<chrono::Utc>)>,
            AircraftMetadataCacheError,
        > {
            Ok(None)
        }
    }

    fn six_aircraft_with_ascending_altitude() -> Vec<NormalizedAircraft> {
        (0..6)
            .map(|i| {
                let mut aircraft = sample_aircraft_with_optional_callsign(
                    &format!("ac{i}"),
                    Some(&format!("CS{i}")),
                );
                // Strictly increasing altitude (within the 0..40_000 range
                // `domain::visibility_score`'s altitude component doesn't
                // clamp-ceiling at) -> strictly increasing Visibility Score,
                // so ranking is deterministic: CS5 highest, CS0 lowest.
                aircraft.altitude_ft = Some(6_000.0 * (i as f64 + 1.0));
                aircraft
            })
            .collect()
    }

    fn six_aircraft_result() -> Result<Vec<NormalizedAircraft>, ProviderError> {
        Ok(six_aircraft_with_ascending_altitude())
    }

    fn always_resolves_to_sample_route(_callsign: &str) -> Result<Route, RouteLookupError> {
        Ok(sample_route())
    }

    #[test]
    fn route_resolution_only_queries_the_top_fids_top_n_callsigns() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: six_aircraft_result,
        };
        let queried = Arc::new(Mutex::new(Vec::new()));
        let route_lookup = FakeRouteLookup {
            queried: Arc::clone(&queried),
            result: always_resolves_to_sample_route,
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: |_| Err(AircraftMetadataLookupError::NotFound),
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || (1..=5).all(|i| queried.lock().unwrap().contains(&format!("CS{i}"))),
                Duration::from_secs(2)
            ),
            "every top-5-ranked (by altitude/Visibility Score) callsign should be queried"
        );
        assert!(
            !queried.lock().unwrap().contains(&"CS0".to_string()),
            "the 6th-ranked (lowest-altitude) callsign should never be queried"
        );
    }

    #[test]
    fn route_resolution_skips_an_aircraft_with_no_callsign_without_a_lookup_call() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || {
                Ok(vec![
                    sample_aircraft_with_optional_callsign("has_callsign", Some("UAL123")),
                    sample_aircraft_with_optional_callsign("no_callsign", None),
                ])
            },
        };
        let queried = Arc::new(Mutex::new(Vec::new()));
        let route_lookup = FakeRouteLookup {
            queried: Arc::clone(&queried),
            result: always_resolves_to_sample_route,
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: |_| Err(AircraftMetadataLookupError::NotFound),
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || !queried.lock().unwrap().is_empty(),
                Duration::from_secs(2)
            ),
            "the callsigned aircraft's route should be queried"
        );
        assert!(
            queried.lock().unwrap().iter().all(|c| c == "UAL123"),
            "the callsign-less aircraft should never be queried"
        );
    }

    #[test]
    fn route_resolution_with_a_fresh_cached_route_never_calls_route_lookup() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || {
                Ok(vec![sample_aircraft_with_optional_callsign(
                    "abc123",
                    Some("UAL123"),
                )])
            },
        };
        let mut seeded = std::collections::HashMap::new();
        seeded.insert("UAL123".to_string(), (sample_route(), chrono::Utc::now()));
        let cache = RouteAwareCache {
            seeded: Mutex::new(seeded),
            upserted_routes: Arc::new(Mutex::new(Vec::new())),
        };
        manager.start_polling(
            provider,
            Some(cache),
            Some(PanicsIfLookupCalled),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || manager.top_routes().contains_key("abc123"),
                Duration::from_secs(2)
            ),
            "a fresh cached route should populate top_routes without ever calling route_lookup \
             (which would panic and silently kill the polling thread, leaving top_routes empty \
             and this assertion timing out instead)"
        );
        assert_eq!(manager.top_routes().get("abc123"), Some(&sample_route()));
    }

    #[test]
    fn route_resolution_with_an_expired_cached_route_calls_route_lookup_and_upserts_the_result() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || {
                Ok(vec![sample_aircraft_with_optional_callsign(
                    "abc123",
                    Some("UAL123"),
                )])
            },
        };
        let mut seeded = std::collections::HashMap::new();
        let expired_at =
            chrono::Utc::now() - chrono::Duration::seconds(ROUTE_CACHE_TTL_SECONDS as i64 + 1);
        seeded.insert("UAL123".to_string(), (sample_route(), expired_at));
        let upserted_routes = Arc::new(Mutex::new(Vec::new()));
        let cache = RouteAwareCache {
            seeded: Mutex::new(seeded),
            upserted_routes: Arc::clone(&upserted_routes),
        };
        let queried = Arc::new(Mutex::new(Vec::new()));
        let route_lookup = FakeRouteLookup {
            queried: Arc::clone(&queried),
            result: always_resolves_to_sample_route,
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: |_| Err(AircraftMetadataLookupError::NotFound),
        };
        manager.start_polling(
            provider,
            Some(cache),
            Some(route_lookup),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || !upserted_routes.lock().unwrap().is_empty(),
                Duration::from_secs(2)
            ),
            "an expired cache entry should trigger a fresh lookup and re-upsert"
        );
        assert!(queried.lock().unwrap().contains(&"UAL123".to_string()));
    }

    /// Tags the returned route with the queried callsign (in `origin_icao`)
    /// so a test can verify which aircraft a resolved route actually
    /// belongs to, not just that *a* route was resolved for *someone*.
    fn route_tagged_with_callsign(callsign: &str) -> Result<Route, RouteLookupError> {
        let mut route = sample_route();
        route.origin_icao = callsign.to_string();
        Ok(route)
    }

    #[test]
    fn route_resolution_handles_a_mixed_cache_hit_and_cache_miss_cycle() {
        // Review patch: exercises all three per-aircraft branches within a
        // single cycle -- a fresh cache hit (no lookup), an expired cache
        // entry (triggers a lookup), and a callsign with no cache entry at
        // all (also triggers a lookup) -- rather than only ever testing one
        // branch in isolation per test.
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || {
                Ok(vec![
                    sample_aircraft_with_optional_callsign("fresh", Some("FRESH1")),
                    sample_aircraft_with_optional_callsign("expired", Some("EXPIRED1")),
                    sample_aircraft_with_optional_callsign("missing", Some("MISSING1")),
                ])
            },
        };
        let mut seeded = std::collections::HashMap::new();
        seeded.insert("FRESH1".to_string(), (sample_route(), chrono::Utc::now()));
        let expired_at =
            chrono::Utc::now() - chrono::Duration::seconds(ROUTE_CACHE_TTL_SECONDS as i64 + 1);
        seeded.insert("EXPIRED1".to_string(), (sample_route(), expired_at));
        let cache = RouteAwareCache {
            seeded: Mutex::new(seeded),
            upserted_routes: Arc::new(Mutex::new(Vec::new())),
        };
        let queried = Arc::new(Mutex::new(Vec::new()));
        let route_lookup = FakeRouteLookup {
            queried: Arc::clone(&queried),
            result: route_tagged_with_callsign,
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: |_| Err(AircraftMetadataLookupError::NotFound),
        };
        manager.start_polling(
            provider,
            Some(cache),
            Some(route_lookup),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || {
                    let routes = manager.top_routes();
                    routes.contains_key("fresh")
                        && routes.contains_key("expired")
                        && routes.contains_key("missing")
                },
                Duration::from_secs(2)
            ),
            "all three aircraft should end up with a resolved route"
        );

        let queried = queried.lock().unwrap();
        assert!(
            !queried.contains(&"FRESH1".to_string()),
            "the fresh cache hit should never trigger a live lookup"
        );
        assert!(
            queried.contains(&"EXPIRED1".to_string()),
            "the expired cache entry should trigger a live lookup"
        );
        assert!(
            queried.contains(&"MISSING1".to_string()),
            "the callsign with no cache entry should trigger a live lookup"
        );
    }

    #[test]
    fn route_resolution_with_a_lookup_error_does_not_panic_and_produces_no_top_routes_entry() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || {
                Ok(vec![sample_aircraft_with_optional_callsign(
                    "abc123",
                    Some("UNKNOWN99"),
                )])
            },
        };
        let route_lookup = FakeRouteLookup {
            queried: Arc::new(Mutex::new(Vec::new())),
            result: |_| Err(RouteLookupError::NotFound),
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: |_| Err(AircraftMetadataLookupError::NotFound),
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || manager.data_source_status() == DataSourceStatus::Live,
                Duration::from_secs(2)
            ),
            "the fetch itself should still succeed even though the route lookup fails"
        );
        assert!(manager.top_routes().is_empty());
    }

    fn route_replace_outcome(call_number: usize) -> Result<Vec<NormalizedAircraft>, ProviderError> {
        if call_number == 0 {
            Ok(vec![sample_aircraft_with_optional_callsign(
                "first",
                Some("UAL111"),
            )])
        } else {
            Ok(vec![sample_aircraft_with_optional_callsign(
                "second",
                Some("UAL222"),
            )])
        }
    }

    #[test]
    fn top_routes_replaces_rather_than_accumulates_across_cycles() {
        let manager = AircraftStateManager::new();
        let provider = CallCountedProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            outcome_for_call: route_replace_outcome,
        };
        let route_lookup = FakeRouteLookup {
            queried: Arc::new(Mutex::new(Vec::new())),
            result: always_resolves_to_sample_route,
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: |_| Err(AircraftMetadataLookupError::NotFound),
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || manager.top_routes().contains_key("first"),
                Duration::from_secs(2)
            ),
            "first cycle should resolve a route for 'first'"
        );
        assert!(
            wait_until(
                || {
                    let routes = manager.top_routes();
                    routes.contains_key("second") && !routes.contains_key("first")
                },
                Duration::from_secs(2)
            ),
            "a later cycle's aircraft should replace, not accumulate alongside, an earlier cycle's"
        );
    }

    /// Records every airline IATA code it's asked to look up, and always
    /// succeeds with a fixed, non-empty byte payload -- content doesn't
    /// matter for these tests, only that a lookup happened and what code it
    /// was for.
    struct FakeLogoLookup {
        queried: Arc<Mutex<Vec<String>>>,
    }

    impl LogoLookup for FakeLogoLookup {
        fn name(&self) -> &'static str {
            "fake"
        }
        async fn lookup_logo(&self, airline_iata: &str) -> Result<Vec<u8>, LogoLookupError> {
            self.queried
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(airline_iata.to_string());
            Ok(vec![0x89, 0x50, 0x4E, 0x47])
        }
    }

    struct AlwaysFailsLogoLookup;

    impl LogoLookup for AlwaysFailsLogoLookup {
        fn name(&self) -> &'static str {
            "always-fails"
        }
        async fn lookup_logo(&self, _airline_iata: &str) -> Result<Vec<u8>, LogoLookupError> {
            Err(LogoLookupError::Unavailable)
        }
    }

    fn sample_route_for_airline(iata: &str) -> Route {
        let mut route = sample_route();
        route.airline_iata = Some(iata.to_string());
        route
    }

    /// Distinct airline per callsign -- `route_replace_outcome`'s own two
    /// aircraft ("first"/`UAL111`, "second"/`UAL222`) each get a different
    /// resolved airline code, so a test can tell the two cycles' logos
    /// apart.
    fn route_with_distinct_airline_per_callsign(callsign: &str) -> Result<Route, RouteLookupError> {
        match callsign {
            "UAL111" => Ok(sample_route_for_airline("UA")),
            "UAL222" => Ok(sample_route_for_airline("DL")),
            _ => Err(RouteLookupError::NotFound),
        }
    }

    #[test]
    fn resolved_logos_accumulates_rather_than_replaces_across_cycles() {
        let manager = AircraftStateManager::new();
        let provider = CallCountedProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            outcome_for_call: route_replace_outcome,
        };
        let route_lookup = FakeRouteLookup {
            queried: Arc::new(Mutex::new(Vec::new())),
            result: route_with_distinct_airline_per_callsign,
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: |_| Err(AircraftMetadataLookupError::NotFound),
        };
        let logo_lookup = FakeLogoLookup {
            queried: Arc::new(Mutex::new(Vec::new())),
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Some(logo_lookup),
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || manager.resolved_logos().contains_key("UA"),
                Duration::from_secs(2)
            ),
            "first cycle should resolve airline UA's logo"
        );
        assert!(
            wait_until(
                || {
                    let logos = manager.resolved_logos();
                    logos.contains_key("DL") && logos.contains_key("UA")
                },
                Duration::from_secs(2)
            ),
            "a later cycle's airline logo should accumulate alongside, not replace, an earlier cycle's -- \
             unlike top_routes/resolved_metadata, which do replace wholesale each cycle"
        );
    }

    fn same_aircraft_every_call(
        _call_number: usize,
    ) -> Result<Vec<NormalizedAircraft>, ProviderError> {
        Ok(vec![sample_aircraft_with_optional_callsign(
            "abc123",
            Some("UAL111"),
        )])
    }

    #[test]
    fn an_already_cached_airline_logo_is_not_refetched_on_a_subsequent_cycle() {
        let manager = AircraftStateManager::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = CallCountedProvider {
            calls: Arc::clone(&calls),
            outcome_for_call: same_aircraft_every_call,
        };
        let route_lookup = FakeRouteLookup {
            queried: Arc::new(Mutex::new(Vec::new())),
            result: |_| Ok(sample_route_for_airline("UA")),
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: |_| Err(AircraftMetadataLookupError::NotFound),
        };
        let logo_queried = Arc::new(Mutex::new(Vec::new()));
        let logo_lookup = FakeLogoLookup {
            queried: Arc::clone(&logo_queried),
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Some(logo_lookup),
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || manager.resolved_logos().contains_key("UA"),
                Duration::from_secs(2)
            ),
            "first cycle should resolve airline UA's logo"
        );
        assert!(
            wait_until(
                || calls.load(AtomicOrdering::SeqCst) >= 2,
                Duration::from_secs(2)
            ),
            "at least 2 fetch cycles should have occurred by now"
        );
        assert_eq!(
            logo_queried
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .len(),
            1,
            "an airline code already cached should not be looked up again on a later cycle"
        );
    }

    #[test]
    fn a_failed_logo_lookup_does_not_block_route_or_metadata_resolution_for_the_same_cycle() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: six_aircraft_result,
        };
        let route_lookup = FakeRouteLookup {
            queried: Arc::new(Mutex::new(Vec::new())),
            result: always_resolves_to_sample_route,
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: always_resolves_to_sample_metadata,
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Some(AlwaysFailsLogoLookup),
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || !manager.top_routes().is_empty() && !manager.resolved_metadata().is_empty(),
                Duration::from_secs(2)
            ),
            "route and metadata resolution should still succeed even though every logo lookup fails"
        );
        assert!(
            manager.resolved_logos().is_empty(),
            "a permanently-failing logo lookup should leave resolved_logos empty, not panic or partially populate it"
        );
    }

    /// Always fails, and records how many times it was actually called --
    /// review patch regression test for the same-cycle dedup fix below.
    struct CallCountingAlwaysFailsLogoLookup {
        calls: Arc<AtomicUsize>,
    }

    impl LogoLookup for CallCountingAlwaysFailsLogoLookup {
        fn name(&self) -> &'static str {
            "call-counting-always-fails"
        }
        async fn lookup_logo(&self, _airline_iata: &str) -> Result<Vec<u8>, LogoLookupError> {
            self.calls.fetch_add(1, AtomicOrdering::SeqCst);
            Err(LogoLookupError::Unavailable)
        }
    }

    #[test]
    fn a_failing_airline_code_shared_by_several_aircraft_is_only_attempted_once_per_cycle() {
        // `six_aircraft_result`/`always_resolves_to_sample_route` resolve
        // the same "UA" airline code for every one of the top `FIDS_TOP_N`
        // (5) aircraft in this cycle's resolution set -- exactly the
        // shared-failing-code scenario the same-cycle dedup fix addresses.
        // Uses a several-second refresh interval (unlike most tests in this
        // file, which deliberately use `test_params`'s fast 0.05s cadence to
        // observe *multiple* cycles quickly) specifically so this test's
        // observation window can't straddle a second real poll cycle --
        // since the lookup always fails, `resolved_logos` never gets a
        // successful entry, so *every* cycle would otherwise legitimately
        // retry "UA" once, which would be indistinguishable from the bug
        // this test exists to catch (multiple attempts *within* one cycle).
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: six_aircraft_result,
        };
        let route_lookup = FakeRouteLookup {
            queried: Arc::new(Mutex::new(Vec::new())),
            result: always_resolves_to_sample_route,
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: always_resolves_to_sample_metadata,
        };
        let logo_calls = Arc::new(AtomicUsize::new(0));
        let logo_lookup = CallCountingAlwaysFailsLogoLookup {
            calls: Arc::clone(&logo_calls),
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Some(logo_lookup),
            Option::<NoOpLogoLookup>::None,
            LivePollParams {
                latitude: 0.0,
                longitude: 0.0,
                observer_altitude_m: None,
                radius_km: 50.0,
                refresh_interval_s: 10.0,
                prediction_mode: PredictionMode::Off,
            },
        );

        assert!(
            wait_until(
                || logo_calls.load(AtomicOrdering::SeqCst) >= 1,
                Duration::from_secs(2)
            ),
            "the logo lookup should have been attempted at least once"
        );
        // Give any (incorrect, pre-fix) extra same-cycle retries a moment to
        // happen before asserting the count stays at exactly 1 -- the next
        // real cycle is 10s away, well outside this window.
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            logo_calls.load(AtomicOrdering::SeqCst),
            1,
            "5 aircraft sharing one failing airline code in the same cycle should result in exactly \
             one lookup attempt for that code, not one per aircraft"
        );
    }

    fn always_resolves_to_sample_metadata(
        _icao_hex: &str,
    ) -> Result<AircraftMetadata, AircraftMetadataLookupError> {
        Ok(sample_metadata())
    }

    #[test]
    fn route_and_metadata_resolution_includes_the_selected_aircraft_even_when_outside_the_top_n() {
        let manager = AircraftStateManager::new();
        // "ac0" has the lowest altitude/Visibility Score of the six -- the
        // 6th-ranked aircraft, outside the top `FIDS_TOP_N` (5).
        manager.set_selected_aircraft(Some("ac0".to_string()));
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: six_aircraft_result,
        };
        let route_lookup = FakeRouteLookup {
            queried: Arc::new(Mutex::new(Vec::new())),
            result: always_resolves_to_sample_route,
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: always_resolves_to_sample_metadata,
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || manager.top_routes().contains_key("ac0")
                    && manager.resolved_metadata().contains_key("ac0"),
                Duration::from_secs(2)
            ),
            "the selected aircraft, though ranked below the top 5, should still get both a \
             resolved route and resolved metadata"
        );
    }

    #[test]
    fn selecting_an_aircraft_wakes_the_polling_loop_immediately() {
        // Review patch regression test: a long refresh interval -- without
        // waking the loop (`set_selected_aircraft` calling
        // `settings_changed.notify_one()`, mirroring `apply_settings_change`),
        // resolution for a newly-selected aircraft would only happen once
        // however much of this 30s interval was already in flight elapses,
        // not "immediately" in any practical sense.
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: six_aircraft_result,
        };
        let route_lookup = FakeRouteLookup {
            queried: Arc::new(Mutex::new(Vec::new())),
            result: always_resolves_to_sample_route,
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: always_resolves_to_sample_metadata,
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            LivePollParams {
                latitude: 0.0,
                longitude: 0.0,
                observer_altitude_m: None,
                radius_km: 50.0,
                refresh_interval_s: 30.0,
                prediction_mode: PredictionMode::Off,
            },
        );

        assert!(
            wait_until(
                || manager.data_source_status() == DataSourceStatus::Live,
                Duration::from_secs(2)
            ),
            "first fetch should happen quickly (a fresh interval's first tick fires immediately)"
        );

        // "ac0" is outside the top 5 -- selecting it after the first cycle
        // must not require waiting out the rest of the 30s interval.
        manager.set_selected_aircraft(Some("ac0".to_string()));

        assert!(
            wait_until(
                || manager.resolved_metadata().contains_key("ac0"),
                Duration::from_secs(2)
            ),
            "selecting an aircraft should wake the polling loop immediately, well within 2s, not \
             wait out the remaining ~30s of the refresh interval"
        );
    }

    #[test]
    fn selected_aircraft_already_inside_the_top_n_is_not_resolved_twice() {
        let manager = AircraftStateManager::new();
        // "ac5" has the highest Visibility Score -- already inside the top
        // `FIDS_TOP_N`; selecting it too must not cause a second lookup for
        // the same aircraft within one cycle.
        manager.set_selected_aircraft(Some("ac5".to_string()));
        let calls = Arc::new(AtomicUsize::new(0));
        // Bounded to exactly one successful cycle (matches
        // `route_replace_outcome`'s own "call 0 succeeds, everything after
        // fails" shape) so `metadata_queried`'s total count can be asserted
        // directly, rather than conflating multiple polling ticks.
        let provider = CallCountedProvider {
            calls: Arc::clone(&calls),
            outcome_for_call: |call_number| {
                if call_number == 0 {
                    six_aircraft_result()
                } else {
                    Err(ProviderError::Unavailable)
                }
            },
        };
        let metadata_queried = Arc::new(Mutex::new(Vec::new()));
        let route_lookup = FakeRouteLookup {
            queried: Arc::new(Mutex::new(Vec::new())),
            result: always_resolves_to_sample_route,
            metadata_queried: Arc::clone(&metadata_queried),
            metadata_result: always_resolves_to_sample_metadata,
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || manager.resolved_metadata().contains_key("ac5"),
                Duration::from_secs(2)
            ),
            "the top-ranked, already-selected aircraft should still resolve"
        );
        // Give the (now-failing) provider a moment to tick again without
        // producing any further resolution activity, then assert the single
        // successful cycle only queried "ac5" once.
        std::thread::sleep(Duration::from_millis(100));
        let queried = metadata_queried.lock().unwrap();
        assert_eq!(
            queried.iter().filter(|hex| *hex == "ac5").count(),
            1,
            "an aircraft that is both top-N-ranked and selected must be resolved once, not twice, \
             per cycle"
        );
    }

    #[test]
    fn selection_pointing_at_a_hex_absent_from_the_current_snapshot_resolves_nothing_extra_and_does_not_panic()
     {
        let manager = AircraftStateManager::new();
        manager.set_selected_aircraft(Some("ghost".to_string()));
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: six_aircraft_result,
        };
        let route_lookup = FakeRouteLookup {
            queried: Arc::new(Mutex::new(Vec::new())),
            result: always_resolves_to_sample_route,
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: always_resolves_to_sample_metadata,
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || manager.data_source_status() == DataSourceStatus::Live,
                Duration::from_secs(2)
            ),
            "a selection pointing at a hex absent from the snapshot must not panic the polling \
             thread or block the ordinary fetch/resolution cycle"
        );
        assert!(!manager.top_routes().contains_key("ghost"));
        assert!(!manager.resolved_metadata().contains_key("ghost"));
    }

    #[test]
    fn clearing_the_selection_stops_expanding_the_resolution_set_on_the_next_cycle() {
        let manager = AircraftStateManager::new();
        manager.set_selected_aircraft(Some("ac0".to_string()));
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: six_aircraft_result,
        };
        let route_lookup = FakeRouteLookup {
            queried: Arc::new(Mutex::new(Vec::new())),
            result: always_resolves_to_sample_route,
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: always_resolves_to_sample_metadata,
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || manager.resolved_metadata().contains_key("ac0"),
                Duration::from_secs(2)
            ),
            "the selection should be resolved while active"
        );

        manager.set_selected_aircraft(None);

        assert!(
            wait_until(
                || !manager.resolved_metadata().contains_key("ac0")
                    && !manager.top_routes().contains_key("ac0"),
                Duration::from_secs(2)
            ),
            "once cleared, a later cycle's resolution set should no longer include the \
             previously-selected, below-the-top-5 aircraft"
        );
    }

    #[test]
    fn resolved_metadata_replaces_rather_than_accumulates_across_cycles() {
        let manager = AircraftStateManager::new();
        let provider = CallCountedProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            outcome_for_call: route_replace_outcome,
        };
        let route_lookup = FakeRouteLookup {
            queried: Arc::new(Mutex::new(Vec::new())),
            result: always_resolves_to_sample_route,
            metadata_queried: Arc::new(Mutex::new(Vec::new())),
            metadata_result: always_resolves_to_sample_metadata,
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Some(route_lookup),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || manager.resolved_metadata().contains_key("first"),
                Duration::from_secs(2)
            ),
            "first cycle should resolve metadata for 'first'"
        );
        assert!(
            wait_until(
                || {
                    let metadata = manager.resolved_metadata();
                    metadata.contains_key("second") && !metadata.contains_key("first")
                },
                Duration::from_secs(2)
            ),
            "a later cycle's aircraft should replace, not accumulate alongside, an earlier cycle's"
        );
    }

    #[test]
    fn route_resolution_is_skipped_entirely_when_cache_is_none() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || {
                Ok(vec![sample_aircraft_with_optional_callsign(
                    "abc123",
                    Some("UAL123"),
                )])
            },
        };
        manager.start_polling(
            provider,
            Option::<NoOpCache>::None,
            Some(PanicsIfLookupCalled),
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || manager.data_source_status() == DataSourceStatus::Live,
                Duration::from_secs(2)
            ),
            "the fetch itself should still succeed with no cache configured"
        );
        assert!(manager.top_routes().is_empty());
    }

    #[test]
    fn route_resolution_is_skipped_entirely_when_route_lookup_is_none() {
        let manager = AircraftStateManager::new();
        let provider = FakeProvider {
            calls: Arc::new(AtomicUsize::new(0)),
            result: || {
                Ok(vec![sample_aircraft_with_optional_callsign(
                    "abc123",
                    Some("UAL123"),
                )])
            },
        };
        manager.start_polling(
            provider,
            Some(RouteAwareCache::empty()),
            Option::<NoOpRouteLookup>::None,
            Option::<NoOpLogoLookup>::None,
            Option::<NoOpLogoLookup>::None,
            test_params(PredictionMode::Off),
        );

        assert!(
            wait_until(
                || manager.data_source_status() == DataSourceStatus::Live,
                Duration::from_secs(2)
            ),
            "the fetch itself should still succeed with no route_lookup configured"
        );
        assert!(manager.top_routes().is_empty());
    }
}
