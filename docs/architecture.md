# Architecture

_Generated 2026-07-27 by the `bmad-document-project` deep scan (full rescan — refreshes the 2026-07-24 initial scan; every file in `src/` was re-read, covering Epics 5-8)._

## Executive summary

FlightScope is a native Linux/Wayland aircraft-spotting desktop application written in Rust, built as a single crate (`flightscope`) around a strict hexagonal (ports & adapters) architecture. A background tokio-driven polling loop fetches nearby aircraft from a user-selectable live ADS-B data provider (ADS-B Exchange or OpenSky Network), computes visibility ranking and (optionally) delay-compensated position prediction, resolves each top-ranked aircraft's commercial route/metadata/logo (or falls back to a manufacturer logo for private/GA traffic) via free third-party lookups, and publishes a snapshot that an egui/eframe UI renders as a ranked list, a zoomable compass view, a detail panel, and a rotating FIDS-style single-aircraft departures board — with live-editable settings (including provider and units) that reconfigure the polling loop without a restart.

## Technology stack

| Category | Technology | Version (Cargo.toml) | Notes |
|---|---|---|---|
| Language | Rust | edition 2024 | |
| GUI framework | egui / eframe | 0.34.1 (resolves to 0.34.3) | Immediate-mode GUI; `ui/` is the sole consumer |
| GUI image support | egui_extras (`image` feature) | 0.34 | Decodes/renders airline and manufacturer logo bytes on the FIDS board |
| Async runtime | tokio | 1.53.1 (`rt`, `time`, `sync`, `macros`) | Single-threaded (`current_thread`) runtime on a dedicated OS thread for the polling loop only — never on the render thread |
| HTTP client | reqwest | 0.13.4 (`json`, `form`, `query`) | ADS-B Exchange, OpenSky (OAuth2 + states), adsbdb.com (route/metadata), pics.avs.io (airline logos), Google favicons (manufacturer logo source script) |
| D-Bus | zbus | 5.18 | Hand-written proxy traits in `adapters/location/geoclue.rs`; blocking API (no tokio needed for this adapter) |
| Serialization | serde, serde_json | 1.0.x | Config TOML + provider/lookup JSON |
| Config format | toml | 1.1 | `Config` is `#[serde(default)]`, parsed once at startup |
| Local cache | rusqlite (`bundled`, `chrono`) | 0.40 | SQLite compiled in, no system dependency; stores aircraft snapshots, routes, and aircraft metadata |
| Time | chrono | 0.4.45 | `DateTime<Utc>` timestamps throughout |
| Logging | log + env_logger | 0.4.27 / 0.11.8 | stderr, `RUST_LOG` env-controlled |

Architecture pattern: **layered hexagonal (ports & adapters)**, single binary, no client/server split, no database migrations (SQLite cache is a set of fixed `CREATE TABLE IF NOT EXISTS` schemas with no versioning).

## Architecture pattern: hexagonal layering

```
        ┌─────────────────────────────────────────────┐
        │                    ui/                       │  driving adapter (egui/eframe)
        │  FlightScopeApp, main_list, compass, detail,  │
        │  fids, settings, direction_callout,           │
        │  confidence_badge, theme                      │
        └─────────────────────┬─────────────────────────┘
                               │ depends only on app/'s public API
                               │ (+ config::{Config,Units,Provider} directly, sanctioned by the
                               │   Capability→Architecture map for Settings/AD-7)
        ┌─────────────────────▼─────────────────────────┐
        │                   app/                         │  AircraftStateManager
        │  sole mutable-state owner (AD-2):              │
        │  snapshot, DataSourceStatus,                   │
        │  ObserverLocationState, LivePollParams,        │
        │  top_routes, resolved_metadata,                │
        │  resolved_logos, resolved_manufacturer_logos,  │
        │  selected_aircraft, the tokio polling loop,     │
        │  settings live-reload + config persistence     │
        └──────┬───────────────┬───────────────┬─────────┘
               │ depends on     │                │
        ┌──────▼──────┐  ┌─────▼──────────────┐  │
        │   ports/     │  │      domain/        │◄─┘
        │ LocationSource,│  pure logic, zero I/O (AD-1)
        │ AircraftProvider,  NormalizedAircraft, │
        │ Cache, RouteLookup, distance/bearing/  │
        │ RouteCache,        elevation/ETA,      │
        │ AircraftMetadataLookup/Cache,          │
        │ LogoLookup (+ own error types per AD-6)│  domain depends on NOTHING
        └──────▲──────┘  └─────────────────────┘  else in this project
               │ implements
        ┌──────┴─────────────────────────────────┐
        │                 adapters/                │  driven adapters — depend on
        │  location/  providers/  cache/  route/    │  domain/ports only, never
        │  logos/                                   │  on a sibling adapter
        └───────────────────────────────────────────┘

        config.rs — depended on by main.rs, app/, and ui/ (Settings) directly;
                    parsed once, mutated through app/ as sole writer (AD-7)
```

## Architecture decisions (as documented in source)

These are referenced by ID (`AD-1` .. `AD-7`) throughout the codebase's own doc comments; this section consolidates what each one actually constrains, reconstructed from those comments (no separate architecture spine document exists in this repo scan's `planning-artifacts/`, which was not read as part of this pass).

- **AD-1 — Domain isolation / dependency direction.** `domain/` depends on nothing else in the project. The dependency arrow points `ports -> domain`, never the reverse — `domain` functions take plain `f64` coordinates, not `ports::Location`. `adapters/*` depend only on `domain`/`ports`, never on a sibling adapter (e.g. `cache` never imports `providers`; `adapters/logos/avs_io.rs` and `adapters/logos/manufacturer_static.rs` never import each other despite both implementing `LogoLookup`). `ui/` depends only on `app/`'s public API — never directly on `adapters/` or `ports/` (with the disclosed, Capability-Map-sanctioned exception of `config::Config`/`Units`/`Provider` for the Settings surface).
- **AD-2 — Single mutable-state owner.** `app::AircraftStateManager` is the sole writer of aircraft snapshot state, `DataSourceStatus`, `ObserverLocationState`, resolved routes/metadata/logos, and the FIDS-relevant selection signal. It owns the full source-fallback decision history and publishes one value each UI surface reads from — no surface infers status locally. Ephemeral UI-local state (selected aircraft, expanded panels, current view, Settings-open flag, compass zoom, FIDS rotation index) is exempted and lives in `ui::FlightScopeApp` directly.
- **AD-3 — Provider-agnostic domain shape.** `NormalizedAircraft` is provider-agnostic; nothing outside `adapters/providers/*` should ever need a provider-specific shape — both `AdsbExchangeSource` and `OpenSkySource` normalize into it. `LocationSource` fallback ordering is also provider-agnostic — `Vec<Box<dyn LocationSource>>`, tried in priority order.
- **AD-4 — The "joined" snapshot shape.** `AircraftWithPrediction` (aircraft + optional `Prediction`) is the published-snapshot shape — computed once per poll cycle when `prediction_mode == Estimated`, not per render frame (this is what satisfies the "prediction must not run in the render loop" NFR by construction). Defined in `app/`, not `domain/`, since it's specifically the *publication* shape, not a domain concept. `RankedAircraft` (aircraft + prediction + `distance_km`/`bearing_deg`/`visibility_score`) is a second, further-derived publication shape, also defined in `app/`.
- **AD-5 — Async scope.** Async/tokio is scoped to provider/lookup I/O and the refresh polling loop only. `LocationSource::fetch` is synchronous/blocking by design (a one-shot startup fetch, run on its own background OS thread — not the render thread, not the tokio runtime). The polling loop runs on a dedicated OS thread with its own single-threaded (`current_thread`) tokio runtime, since `eframe::run_native` blocks the main thread with its own event loop. Route/metadata/logo resolution (both `RouteLookup`/`AircraftMetadataLookup` via adsbdb.com and `LogoLookup` via avs.io or the local manufacturer-logo file source) runs inside that same loop, awaited per cycle, never on the render thread.
- **AD-6 — Per-port error types, latest-snapshot cache.** Each port (`LocationSource`, `AircraftProvider`, `Cache`, `RouteLookup`, `RouteCache`, `AircraftMetadataLookup`, `AircraftMetadataCache`, `LogoLookup`) has its own dedicated error enum — never conflated (a `Cache` failure and a provider failure must stay distinguishable to `app/`'s error handling). `Cache`/`RouteCache`/`AircraftMetadataCache` are latest-snapshot-shaped: one row per key (ICAO Hex, callsign, or ICAO Hex respectively), upsert semantics with a TTL enforced by the caller (`app/`), never a time-series/track log. V1 ships fixed SQLite schemas with no migration strategy.
- **AD-7 — Config lifecycle.** `Config` is parsed once from TOML at startup; no component re-reads the raw file afterward. Mutation flows through `app/` as the sole writer: a confirmed Settings change updates in-memory state and pushes a reload signal to subscribed adapters (the polling loop), and `app/` also owns whether/when the change is persisted back to the TOML file (`AircraftStateManager::persist_config`). `ui/settings.rs` never calls `Config::save` or mutates a shared `Config` directly — it returns the fully-updated `Config` only on the frame a valid change commits, and the caller (`ui::FlightScopeApp`) routes it through `app/`.

## Data architecture

There is no external/relational database — the only persistent local stores are:

1. **`config.toml`** (via `config::Config`, `serde`/`toml`) — user settings: manual location, detection radius, observer altitude, refresh interval, prediction mode, dark mode, units, live-data provider selection (`Provider::AdsbExchange` / `Provider::OpenSky`). Written only by `Config::save`, called only from `AircraftStateManager::persist_config`.
2. **`cache.db`** (SQLite via `rusqlite`, `bundled`) — three tables, all upsert-only (`INSERT OR REPLACE`), no history, no eviction policy:
   - `aircraft_cache` — one row per `icao_hex` (`PRIMARY KEY`), all `NormalizedAircraft` fields as columns, `data_timestamp` stored as TEXT (RFC3339). The 24-hour freshness ceiling for using it as a provider-failure fallback is enforced in `app/` (`MAX_CACHE_FALLBACK_AGE_SECONDS`), not in the schema.
   - `route_cache` — one row per callsign, the resolved `Route` (origin/destination ICAO+IATA+name, airline name/IATA/ICAO) plus a cached-at timestamp; TTL enforced in `app/` (`ROUTE_CACHE_TTL_SECONDS`).
   - `metadata_cache` — one row per `icao_hex`, the resolved `AircraftMetadata` (registration, type description, ICAO type, manufacturer, registered owner, photo URL) plus a cached-at timestamp; TTL enforced in `app/` (`AIRCRAFT_METADATA_CACHE_TTL_SECONDS`).
3. **`assets/manufacturer-logos/*.png`** (local filesystem, gitignored) — static manufacturer logo image files, populated locally by `scripts/fetch-manufacturer-logos.sh`, read by `adapters::logos::manufacturer_static::StaticManufacturerLogoSource`. Not a cache of a live lookup — there is no known free API keyed by manufacturer name, so this is a one-time, developer-run asset population step rather than a runtime fetch.

In-memory shared state (all behind `Arc<Mutex<_>>`, owned by `AircraftStateManager`):

- `snapshot: Vec<AircraftWithPrediction>` — the current published aircraft list.
- `data_source_status: DataSourceStatus` (`Live` / `Stale` / `Offline`).
- `observer_location: ObserverLocationState` (`Pending` / `Resolved(Location)` / `Failed`).
- `live_poll_params: LivePollParams` — the polling-relevant subset of `Config`, re-read fresh every poll tick.
- `top_routes: HashMap<icao_hex, Route>` and `resolved_metadata: HashMap<icao_hex, AircraftMetadata>` — replaced wholesale each poll cycle, for the top `FIDS_TOP_N` aircraft by Visibility Score plus the currently-selected aircraft if it's outside that set.
- `resolved_logos: HashMap<airline_iata, Vec<u8>>` and `resolved_manufacturer_logos: HashMap<manufacturer_name, Vec<u8>>` — accumulate across poll cycles rather than being replaced (a logo doesn't go stale the way a per-aircraft route resolution does), in-memory only, no SQLite persistence.
- `selected_aircraft: Option<String>` — the ICAO hex currently selected in the Detail pane, written by `ui/` and read by the polling loop to widen the route/metadata resolution set beyond the top `FIDS_TOP_N`.
- `settings_changed: tokio::sync::Notify` — wakes the polling loop's `tokio::select!` immediately on a Settings commit, instead of waiting out however much of the current interval is already in flight.

**Locking discipline**: `snapshot` and `data_source_status` are always locked together, snapshot first then status, both when writing (the polling loop) and when reading (`ui::FlightScopeApp::ui`) — this prevents a torn read where freshly-published aircraft data is paired with the previous cycle's status. `top_routes` and `resolved_metadata` are similarly committed under one shared critical section each cycle, so a concurrent UI read never pairs one cycle's routes with a different cycle's metadata. `apply_settings_change` similarly locks `live_poll_params` and `observer_location` together so the two can never be observed out of sync. `resolved_logos`/`resolved_manufacturer_logos` are each committed under their own separate lock — the same-cycle-consistency concern doesn't apply to a monotonically-growing, never-replaced cache.

## Component overview

| Component | File | Responsibility |
|---|---|---|
| `NormalizedAircraft`, math functions | `domain/mod.rs` | Provider-agnostic aircraft record; haversine distance, initial bearing, 8-point compass naming, elevation angle, visibility scoring, ETA-overhead estimate, delay-compensated position prediction, unit/route-string formatting conversions. |
| `LocationSource`, `AircraftProvider`, `Cache`, `RouteLookup`, `RouteCache`, `AircraftMetadataLookup`, `AircraftMetadataCache`, `LogoLookup` | `ports/mod.rs` | The eight trait boundaries + their dedicated error enums, plus the `Route`/`AircraftMetadata` shared data shapes. |
| `ManualSource`, `GeoclueSource`, `GpsdSource` | `adapters/location/*.rs` | FR-4 priority-ordered location fallback chain. |
| `AdsbExchangeSource` | `adapters/providers/adsb_exchange.rs` | Live aircraft data from ADS-B Exchange's v2 REST API (the default provider). |
| `OpenSkySource` | `adapters/providers/opensky.rs` | Live aircraft data from OpenSky Network's REST API, OAuth2 client-credentials authenticated; user-selectable alternative provider. |
| `SqliteCache` | `adapters/cache/sqlite.rs` | Implements `Cache` + `RouteCache` + `AircraftMetadataCache` against one local SQLite file. |
| `AdsbdbSource` | `adapters/route/adsbdb.rs` | Implements both `RouteLookup` and `AircraftMetadataLookup` against adsbdb.com's free, unauthenticated callsign-to-route / ICAO-hex-to-metadata APIs. |
| `AvsIoSource` | `adapters/logos/avs_io.rs` | `LogoLookup` for airline logos, keyed by IATA code, via pics.avs.io. |
| `StaticManufacturerLogoSource` | `adapters/logos/manufacturer_static.rs` | `LogoLookup` for manufacturer logos, keyed by (normalized) manufacturer name, reading local gitignored PNG files populated by `scripts/fetch-manufacturer-logos.sh`. |
| `AircraftStateManager` | `app/mod.rs` | Sole mutable-state owner; owns the tokio polling loop (fetch → route/metadata/logo resolution → publish), settings live-reload, config persistence. |
| `FlightScopeApp` | `ui/mod.rs` | Root `eframe::App`; panel layout, view switching (List/Compass/FIDS), status banner, Settings/Detail panel wiring. |
| Main List | `ui/main_list.rs` | Ranked aircraft rows (`visibility_score` sort), click-to-select, resolved route/metadata identity line. |
| Compass View | `ui/compass.rs` | Zoomable compass rose + plotted aircraft markers (amber/cyan), selective commercial-flight callsign labels. |
| Aircraft Detail | `ui/detail.rs` | Side panel with full aircraft field detail, resolved registration/manufacturer/type/owner/route where available. |
| FIDS board | `ui/fids.rs` | Departures-board-style panel that rotates through the top 5 nearby aircraft by Visibility Score, one at a time; shows the resolved route, and an airline logo (or a manufacturer logo fallback for aircraft with no resolved airline). |
| Direction callout | `ui/direction_callout.rs` | Shared "Look {direction}, {bearing}°, Elevation {angle}°" component (Main List + Detail). |
| Confidence badge | `ui/confidence_badge.rs` | High/Medium/Low prediction-confidence indicator. |
| Settings panel | `ui/settings.rs` | Live-editable `Config` surface with inline validation: location, unit-aware detection radius, provider-aware refresh interval, prediction mode, dark mode, units, live-data provider. |
| Theme | `ui/theme.rs` | DESIGN.md token system (colors, spacing, rounding, fonts) transcribed verbatim; dark/light `Palette`. |

## Provider / data flow (happy path)

1. `main()` loads `Config` (defaults on missing/first-run file).
2. A background OS thread resolves observer location via the FR-4 chain (`manual → geoclue → gpsd`), then calls `AircraftStateManager::start_polling` with the `Config`-selected `AircraftProvider` (`AdsbExchangeSource` or `OpenSkySource`), plus `Option<SqliteCache>`, `Option<AdsbdbSource>` (route + metadata lookup), `Option<AvsIoSource>` (airline logos), `Option<StaticManufacturerLogoSource>` (manufacturer logos), and `LivePollParams`.
3. `start_polling` spawns its own OS thread running a single-threaded tokio runtime, looping on `tokio::select!` between `interval.tick()` and the `settings_changed` notification.
4. Each tick: re-reads `live_poll_params`, calls `provider.fetch(lat, lon, radius_km)`.
   - **Success**: normalizes to `AircraftWithPrediction` (attaching `domain::predict` only if `prediction_mode == Estimated`), publishes `snapshot`+`Live` atomically, upserts every aircraft into the cache (if configured, best-effort/logged-on-failure). Then, for the top `FIDS_TOP_N` aircraft by Visibility Score (plus the currently-selected one if outside that set): resolves route + metadata (cache-then-live-lookup-then-cache-again, TTL-gated), publishes both under one paired lock. Then resolves an airline logo for any newly-seen `airline_iata` (accumulating cache), and a manufacturer logo for any aircraft in that same resolution set that has *no* resolved airline (also an accumulating cache) — the FIDS board's private/GA fallback case.
   - **Failure**: attempts a cache fallback (`get_all_aircraft`, filtered to entries younger than 24h) — publishes that as `Stale` if any usable rows exist, otherwise leaves the existing snapshot untouched and publishes `Offline`.
5. `ui::FlightScopeApp::ui()` polls the shared state once a second (`STATE_POLL_INTERVAL`, since eframe's reactive repaint mode won't otherwise notice background-thread updates), renders the ranked/plotted/rotating-board aircraft for the active view (List/Compass/FIDS), and dims everything when `DataSourceStatus != Live`.
6. A Settings commit in `ui/settings.rs` returns an updated `Config`; `FlightScopeApp` persists it via `manager.persist_config` and (only if an observer position already exists) pushes the polling-relevant subset through `manager.apply_settings_change`, which updates `live_poll_params`+`observer_location` atomically and wakes the polling loop immediately.

## Testing strategy

See [development-guide.md](./development-guide.md#test) for commands and per-layer testing conventions (pure-function exhaustive testing in `domain/`, in-memory SQLite testing for the cache adapter, live-endpoint-verified HTTP adapters with the actual network call isolated behind a narrow function, hand-rolled test-double-driven end-to-end tests for the polling loop in `app/`, and synthetic-input-event click/type simulation for `ui/` widgets).

## Deployment architecture

Still no CI/CD, containerization, or packaging manifests exist in this repository as of this scan — the supported path is building from source, now via either `cargo build --release` directly or the `Makefile`'s `make release`/`make install` targets (see [development-guide.md](./development-guide.md#deployment)).
