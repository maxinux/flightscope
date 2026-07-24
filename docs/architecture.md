# Architecture

_Generated 2026-07-24 by the `bmad-document-project` deep scan (deep scan level — every file in `src/` was read)._

## Executive summary

FlightScope is a native Linux/Wayland aircraft-spotting desktop application written in Rust, built as a single crate (`flightscope`) around a strict hexagonal (ports & adapters) architecture. A background tokio-driven polling loop fetches nearby aircraft from a live ADS-B data provider, computes visibility ranking and (optionally) delay-compensated position prediction, and publishes a snapshot that an egui/eframe UI renders as a ranked list, a compass view, and a detail panel — with live-editable settings that reconfigure the polling loop without a restart.

## Technology stack

| Category | Technology | Version (Cargo.toml) | Notes |
|---|---|---|---|
| Language | Rust | edition 2024 | |
| GUI framework | egui / eframe | 0.34.1 | Immediate-mode GUI; `ui/` is the sole consumer |
| Async runtime | tokio | 1.53.1 (`rt`, `time`, `sync`, `macros`) | Single-threaded (`current_thread`) runtime on a dedicated OS thread for the polling loop only — never on the render thread |
| HTTP client | reqwest | 0.13.4 (`json`) | Used by `adapters/providers/adsb_exchange.rs` only |
| D-Bus | zbus | 5.18 | Hand-written proxy traits in `adapters/location/geoclue.rs`; blocking API (no tokio needed for this adapter) |
| Serialization | serde, serde_json | 1.0.x | Config TOML + provider JSON |
| Config format | toml | 1.1 | `Config` is `#[serde(default)]`, parsed once at startup |
| Local cache | rusqlite (`bundled`, `chrono`) | 0.40 | SQLite compiled in, no system dependency |
| Time | chrono | 0.4.45 | `DateTime<Utc>` timestamps throughout |
| Logging | log + env_logger | 0.4.27 / 0.11.8 | stderr, `RUST_LOG` env-controlled |

Architecture pattern: **layered hexagonal (ports & adapters)**, single binary, no client/server split, no database migrations (SQLite cache is a single fixed `CREATE TABLE IF NOT EXISTS` schema with no versioning).

## Architecture pattern: hexagonal layering

```
        ┌─────────────────────────────────────────┐
        │                  ui/                     │  driving adapter (egui/eframe)
        │  FlightScopeApp, main_list, compass,     │
        │  detail, settings, direction_callout,    │
        │  confidence_badge, theme                 │
        └───────────────────┬───────────────────────┘
                             │ depends only on app/'s public API
                             │ (+ config::{Config,Units,Provider} directly, sanctioned by the
                             │   Capability→Architecture map for Settings/AD-7)
        ┌───────────────────▼───────────────────────┐
        │                 app/                       │  AircraftStateManager
        │  sole mutable-state owner (AD-2):          │
        │  snapshot, DataSourceStatus,               │
        │  ObserverLocationState, LivePollParams,    │
        │  the tokio polling loop, settings          │
        │  live-reload + config persistence          │
        └──────────┬───────────────────┬─────────────┘
                    │ depends on        │ depends on
        ┌───────────▼─────────┐  ┌──────▼──────────────┐
        │       ports/         │  │      domain/         │  pure logic, zero I/O (AD-1)
        │  LocationSource,      │◄─┤  NormalizedAircraft, │  domain depends on NOTHING else
        │  AircraftProvider,    │  │  distance/bearing/   │  in this project
        │  Cache (+ own error   │  │  elevation/ETA,      │
        │  types per AD-6)      │  │  visibility_score,   │
        └───────────▲───────────┘  │  Prediction/predict, │
                    │ implements    │  unit conversions    │
        ┌───────────┴───────────┐  └──────────────────────┘
        │       adapters/         │  driven adapters — depend on domain/ports only,
        │  location/  providers/  │  never on a sibling adapter
        │  cache/                 │
        └─────────────────────────┘

        config.rs — depended on by main.rs, app/, and ui/ (Settings) directly;
                    parsed once, mutated through app/ as sole writer (AD-7)
```

## Architecture decisions (as documented in source)

These are referenced by ID (`AD-1` .. `AD-7`) throughout the codebase's own doc comments; this section consolidates what each one actually constrains, reconstructed from those comments (no separate architecture spine document exists in this repo scan's `planning-artifacts/`, which was not read as part of this pass).

- **AD-1 — Domain isolation / dependency direction.** `domain/` depends on nothing else in the project. The dependency arrow points `ports -> domain`, never the reverse — `domain` functions take plain `f64` coordinates, not `ports::Location`. `adapters/*` depend only on `domain`/`ports`, never on a sibling adapter (e.g. `cache` never imports `providers`). `ui/` depends only on `app/`'s public API — never directly on `adapters/` or `ports/` (with the disclosed, Capability-Map-sanctioned exception of `config::Config`/`Units`/`Provider` for the Settings surface).
- **AD-2 — Single mutable-state owner.** `app::AircraftStateManager` is the sole writer of aircraft snapshot state, `DataSourceStatus`, and `ObserverLocationState`. It owns the full source-fallback decision history and publishes one value each UI surface reads from — no surface infers status locally. Ephemeral UI-local state (selected aircraft, expanded panels, current view, Settings-open flag) is exempted and lives in `ui::FlightScopeApp` directly.
- **AD-3 — Provider-agnostic domain shape.** `NormalizedAircraft` is provider-agnostic; nothing outside `adapters/providers/*` should ever need a provider-specific shape. `LocationSource` fallback ordering is also provider-agnostic — `Vec<Box<dyn LocationSource>>`, tried in priority order.
- **AD-4 — The "joined" snapshot shape.** `AircraftWithPrediction` (aircraft + optional `Prediction`) is the published-snapshot shape — computed once per poll cycle when `prediction_mode == Estimated`, not per render frame (this is what satisfies the "prediction must not run in the render loop" NFR by construction). Defined in `app/`, not `domain/`, since it's specifically the *publication* shape, not a domain concept.
- **AD-5 — Async scope.** Async/tokio is scoped to provider I/O and the refresh polling loop only. `LocationSource::fetch` is synchronous/blocking by design (a one-shot startup fetch, run on its own background OS thread — not the render thread, not the tokio runtime). The polling loop runs on a dedicated OS thread with its own single-threaded (`current_thread`) tokio runtime, since `eframe::run_native` blocks the main thread with its own event loop.
- **AD-6 — Per-port error types, latest-snapshot cache.** Each port (`LocationSource`, `AircraftProvider`, `Cache`) has its own dedicated error enum — never conflated (a `Cache` failure and a provider failure must stay distinguishable to `app/`'s error handling). `Cache` is latest-snapshot-shaped: one row per aircraft (keyed by ICAO Hex), upsert semantics, never a time-series/track log. V1 ships a single fixed SQLite schema with no migration strategy.
- **AD-7 — Config lifecycle.** `Config` is parsed once from TOML at startup; no component re-reads the raw file afterward. Mutation flows through `app/` as the sole writer: a confirmed Settings change updates in-memory state and pushes a reload signal to subscribed adapters (the polling loop), and `app/` also owns whether/when the change is persisted back to the TOML file (`AircraftStateManager::persist_config`). `ui/settings.rs` never calls `Config::save` or mutates a shared `Config` directly — it returns the fully-updated `Config` only on the frame a valid change commits, and the caller (`ui::FlightScopeApp`) routes it through `app/`.

## Data architecture

There is no external/relational database — the only persistent local stores are:

1. **`config.toml`** (via `config::Config`, `serde`/`toml`) — user settings: manual location, detection radius, observer altitude, refresh interval, prediction mode, dark mode, units, provider selection. Written only by `Config::save`, called only from `AircraftStateManager::persist_config`.
2. **`cache.db`** (SQLite via `rusqlite`, `bundled`) — a single `aircraft_cache` table, one row per `icao_hex` (`PRIMARY KEY`), all `NormalizedAircraft` fields as columns, `data_timestamp` stored as TEXT (RFC3339 via chrono's rusqlite integration). Upsert-only (`INSERT OR REPLACE`); no history, no eviction policy — the 24-hour freshness ceiling for using it as a provider-failure fallback is enforced in `app/` (`MAX_CACHE_FALLBACK_AGE_SECONDS`), not in the schema.

In-memory shared state (all behind `Arc<Mutex<_>>`, owned by `AircraftStateManager`):

- `snapshot: Vec<AircraftWithPrediction>` — the current published aircraft list.
- `data_source_status: DataSourceStatus` (`Live` / `Stale` / `Offline`).
- `observer_location: ObserverLocationState` (`Pending` / `Resolved(Location)` / `Failed`).
- `live_poll_params: LivePollParams` — the polling-relevant subset of `Config`, re-read fresh every poll tick.
- `settings_changed: tokio::sync::Notify` — wakes the polling loop's `tokio::select!` immediately on a Settings commit, instead of waiting out however much of the current interval is already in flight.

**Locking discipline**: `snapshot` and `data_source_status` are always locked together, snapshot first then status, both when writing (the polling loop) and when reading (`ui::FlightScopeApp::ui`) — this prevents a torn read where freshly-published aircraft data is paired with the previous cycle's status. `apply_settings_change` similarly locks `live_poll_params` and `observer_location` together so the two can never be observed out of sync.

## Component overview

| Component | File | Responsibility |
|---|---|---|
| `NormalizedAircraft`, math functions | `domain/mod.rs` | Provider-agnostic aircraft record; haversine distance, initial bearing, 8-point compass naming, elevation angle, visibility scoring, ETA-overhead estimate, delay-compensated position prediction, unit conversions. |
| `LocationSource`, `AircraftProvider`, `Cache` | `ports/mod.rs` | The three trait boundaries + `Location`/`LocationError`/`ProviderError`/`CacheError`. |
| `ManualSource`, `GeoclueSource`, `GpsdSource` | `adapters/location/*.rs` | FR-4 priority-ordered location fallback chain. |
| `AdsbExchangeSource` | `adapters/providers/adsb_exchange.rs` | Live aircraft data from ADS-B Exchange's v2 REST API. |
| `SqliteCache` | `adapters/cache/sqlite.rs` | Local latest-snapshot aircraft cache. |
| `AircraftStateManager` | `app/mod.rs` | Sole mutable-state owner; owns the tokio polling loop, settings live-reload, config persistence. |
| `FlightScopeApp` | `ui/mod.rs` | Root `eframe::App`; panel layout, view switching (List/Compass), status banner, Settings/Detail panel wiring. |
| Main List | `ui/main_list.rs` | Ranked aircraft rows (`visibility_score` sort), click-to-select. |
| Compass View | `ui/compass.rs` | Static compass rose + plotted aircraft markers. |
| Aircraft Detail | `ui/detail.rs` | Side panel with full aircraft field detail. |
| Direction callout | `ui/direction_callout.rs` | Shared "Look {direction}, {bearing}°, Elevation {angle}°" component (Main List + Detail). |
| Confidence badge | `ui/confidence_badge.rs` | High/Medium/Low prediction-confidence indicator. |
| Settings panel | `ui/settings.rs` | Live-editable `Config` surface with inline validation. |
| Theme | `ui/theme.rs` | DESIGN.md token system (colors, spacing, rounding, fonts) transcribed verbatim; dark/light `Palette`. |

## Provider / data flow (happy path)

1. `main()` loads `Config` (defaults on missing/first-run file).
2. A background OS thread resolves observer location via the FR-4 chain (`manual → geoclue → gpsd`), then calls `AircraftStateManager::start_polling(AdsbExchangeSource, Option<SqliteCache>, LivePollParams)`.
3. `start_polling` spawns its own OS thread running a single-threaded tokio runtime, looping on `tokio::select!` between `interval.tick()` and the `settings_changed` notification.
4. Each tick: re-reads `live_poll_params`, calls `provider.fetch(lat, lon, radius_km)`.
   - **Success**: normalizes to `AircraftWithPrediction` (attaching `domain::predict` only if `prediction_mode == Estimated`), publishes `snapshot`+`Live` atomically, upserts every aircraft into the cache (if configured, best-effort/logged-on-failure).
   - **Failure**: attempts a cache fallback (`get_all_aircraft`, filtered to entries younger than 24h) — publishes that as `Stale` if any usable rows exist, otherwise leaves the existing snapshot untouched and publishes `Offline`.
5. `ui::FlightScopeApp::ui()` polls the shared state once a second (`STATE_POLL_INTERVAL`, since eframe's reactive repaint mode won't otherwise notice background-thread updates), renders the ranked/plotted aircraft, and dims everything when `DataSourceStatus != Live`.
6. A Settings commit in `ui/settings.rs` returns an updated `Config`; `FlightScopeApp` persists it via `manager.persist_config` and (only if an observer position already exists) pushes the polling-relevant subset through `manager.apply_settings_change`, which updates `live_poll_params`+`observer_location` atomically and wakes the polling loop immediately.

## Testing strategy

See [development-guide.md](./development-guide.md#test) for commands and per-layer testing conventions (pure-function exhaustive testing in `domain/`, in-memory SQLite testing for the cache adapter, hand-rolled test-double-driven end-to-end tests for the polling loop in `app/`, and synthetic-input-event click simulation for `ui/` widgets).

## Deployment architecture

Not yet defined — see [development-guide.md](./development-guide.md#deployment). No CI/CD, containerization, or packaging manifests exist in this repository as of this scan; the only supported path today is building from source with `cargo build --release`.
