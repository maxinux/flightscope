# Source Tree Analysis

_Generated 2026-07-24 by the `bmad-document-project` deep scan._

FlightScope is a single-crate Rust monolith with a strict hexagonal
(ports & adapters) layout. Dependency direction flows one way:

```
ui -> app -> ports -> domain
             ^
adapters ----+   (adapters depend on ports + domain only, never on each other)
config -> (used by main, app, ui)
```

`domain/` depends on nothing else in the project (architecture decision
AD-1). No module reaches "sideways" into a sibling — e.g. `adapters/cache`
never imports `adapters/providers`.

```
flightscope/
├── Cargo.toml               # crate manifest — egui/eframe, tokio, reqwest, rusqlite, zbus, chrono
├── Cargo.lock
├── LICENSE                  # GPL-3.0-only
├── assets/
│   └── icon-512.png         # bundled app icon (loaded via include_bytes! in main.rs)
├── docs/                    # ← this documentation set (bmad-document-project output)
├── _bmad/, _bmad-output/    # BMAD Method planning artifacts, stories, sprint tracking (not shipped code)
├── .bmad-loop/              # BMAD loop-runner config/cache (tooling, not shipped code)
└── src/
    ├── lib.rs                       # crate root: `pub mod` declarations only, module doc comment names each layer
    ├── main.rs                      # binary entry point: config load, location resolution thread, eframe::run_native
    ├── config.rs                    # Config, typed settings, TOML load/save, XDG path resolution
    │
    ├── domain/
    │   └── mod.rs                   # pure logic: NormalizedAircraft, distance/bearing/elevation, visibility_score,
    │                                 #   eta_overhead_minutes, Prediction/predict, unit conversions. Zero I/O.
    │
    ├── ports/
    │   └── mod.rs                   # trait definitions: LocationSource, AircraftProvider, Cache + their error types
    │
    ├── adapters/                    # driven adapters implementing the ports/ traits
    │   ├── mod.rs
    │   ├── location/
    │   │   ├── mod.rs
    │   │   ├── manual.rs             # LocationSource: user-entered coordinates (FR4 priority 1)
    │   │   ├── geoclue.rs            # LocationSource: Geoclue2 over D-Bus via hand-written zbus proxies (priority 2)
    │   │   └── gpsd.rs               # LocationSource: gpsd over hand-rolled TCP/JSON client (priority 3)
    │   ├── providers/
    │   │   ├── mod.rs
    │   │   └── adsb_exchange.rs      # AircraftProvider: ADS-B Exchange v2 REST API (the only live-data provider)
    │   └── cache/
    │       ├── mod.rs
    │       └── sqlite.rs             # Cache: SQLite-backed latest-snapshot store (rusqlite, bundled)
    │
    ├── app/
    │   └── mod.rs                    # AircraftStateManager — sole mutable-state owner (AD-2): snapshot,
    │                                  #   DataSourceStatus, ObserverLocationState, LivePollParams, the tokio
    │                                  #   polling loop, and the Settings live-reload/persistence entry points
    │
    └── ui/                           # the driving adapter — egui/eframe views
        ├── mod.rs                    # FlightScopeApp (root eframe::App), view switching, status banner, panel wiring
        ├── theme.rs                  # DESIGN.md token system: Palette, spacing, rounding, font ids
        ├── main_list.rs              # Main List: ranked aircraft rows, visibility-score sort, click-to-select
        ├── compass.rs                # Compass View: static rose + plotted aircraft markers
        ├── detail.rs                 # Aircraft Detail side panel
        ├── direction_callout.rs      # shared "Look {direction}, {bearing}°, Elevation {angle}°" component
        ├── confidence_badge.rs       # High/Medium/Low prediction-confidence badge
        └── settings.rs               # Settings panel: live-editable Config surface (Epic 4)
```

## Critical directories

| Path | Purpose |
|---|---|
| `src/domain/` | All physics/scoring math (haversine distance, bearing, elevation angle, ETA, visibility score, delay-compensated position prediction). Pure `f64 -> f64`/struct functions, exhaustively unit tested, no dependency on any other module in the project. |
| `src/ports/` | The three trait boundaries (`LocationSource`, `AircraftProvider`, `Cache`) plus their dedicated error enums. `domain` and `app` code against these traits, never concrete adapters. |
| `src/adapters/` | Real-world I/O: D-Bus (Geoclue2), raw TCP/JSON (gpsd), HTTPS REST (ADS-B Exchange), SQLite (local cache). Each submodule only imports `domain`/`ports`. |
| `src/app/` | `AircraftStateManager`: the only place that mutates shared aircraft/location/status state, owns the background tokio polling thread, and is the sole writer for Settings-driven config persistence and live reload. |
| `src/ui/` | egui/eframe rendering. Depends only on `app/`'s public API and `config::Config`/`Units`/`Provider` types (per the Capability→Architecture map, `ui/` is allowed direct `config` access for Settings) — never reaches into `adapters/` or `ports/` directly. |

## Entry points

- `src/main.rs::main()` — binary entry point. Loads config synchronously (local file read, safe pre-window), spawns a background OS thread for FR-4 location resolution + starts aircraft polling on success, then hands off to `eframe::run_native`.
- `src/lib.rs` — crate root; re-exports the five top-level modules so `main.rs` and the integration test surface (`#[cfg(test)]` modules throughout) can address them as `flightscope::<module>`.

## Integration points

- `adapters/providers/adsb_exchange.rs` → ADS-B Exchange's `gateway.adsbexchange.com` v2 REST API, authenticated via the `FLIGHTSCOPE_ADSBX_API_KEY` environment variable (never stored in the TOML config).
- `adapters/location/geoclue.rs` → the `org.freedesktop.GeoClue2` D-Bus service (session bus), via hand-written `zbus` proxy traits.
- `adapters/location/gpsd.rs` → a local `gpsd` daemon on `127.0.0.1:2947`, plain-JSON TCP protocol.
- `adapters/cache/sqlite.rs` → a local SQLite file at `$XDG_CACHE_HOME/flightscope/cache.db`.
- `config.rs` → a local TOML file at `$XDG_CONFIG_HOME/flightscope/config.toml`, read once at startup and written back only through `app::AircraftStateManager::persist_config`.
