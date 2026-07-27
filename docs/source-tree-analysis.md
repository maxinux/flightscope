# Source Tree Analysis

_Generated 2026-07-27 by the `bmad-document-project` deep scan (full rescan — refreshes the 2026-07-24 initial scan to cover Epics 5-8's new adapters/UI)._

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
never imports `adapters/providers`, and `adapters/logos/avs_io.rs` never
imports `adapters/logos/manufacturer_static.rs` despite both implementing
the same `LogoLookup` trait.

```
flightscope/
├── Cargo.toml               # crate manifest — egui/eframe(+egui_extras), tokio, reqwest, rusqlite, zbus, chrono
├── Cargo.lock
├── LICENSE                  # GPL-3.0-only
├── Makefile                  # build/run/test/lint/ci/install convenience targets (`make help` to list)
├── assets/
│   ├── icon-512.png         # bundled app icon (loaded via include_bytes! in main.rs)
│   └── manufacturer-logos/  # gitignored — populated locally by scripts/fetch-manufacturer-logos.sh
├── scripts/
│   └── fetch-manufacturer-logos.sh  # populates assets/manufacturer-logos/ from Google's favicon endpoint
├── docs/                    # ← this documentation set (bmad-document-project output)
├── _bmad/, _bmad-output/    # BMAD Method planning artifacts, stories, sprint tracking (not shipped code)
├── .bmad-loop/              # BMAD loop-runner config/cache (tooling, not shipped code)
└── src/
    ├── lib.rs                       # crate root: `pub mod` declarations only, module doc comment names each layer
    ├── main.rs                      # binary entry point: config load, location resolution thread, provider construction, eframe::run_native
    ├── config.rs                    # Config, typed settings (incl. Provider enum), TOML load/save, XDG path resolution
    │
    ├── domain/
    │   └── mod.rs                   # pure logic: NormalizedAircraft, distance/bearing/elevation, visibility_score,
    │                                 #   eta_overhead_minutes, Prediction/predict, format_route, unit conversions. Zero I/O.
    │
    ├── ports/
    │   └── mod.rs                   # trait definitions: LocationSource, AircraftProvider, Cache, RouteLookup,
    │                                 #   RouteCache, AircraftMetadataLookup, AircraftMetadataCache, LogoLookup
    │                                 #   (+ their error types), Route/AircraftMetadata shared shapes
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
    │   │   ├── adsb_exchange.rs      # AircraftProvider: ADS-B Exchange v2 REST API (default provider)
    │   │   └── opensky.rs            # AircraftProvider: OpenSky Network REST API, OAuth2 client-credentials
    │   ├── route/
    │   │   ├── mod.rs
    │   │   └── adsbdb.rs             # RouteLookup + AircraftMetadataLookup: adsbdb.com free callsign/ICAO-hex API
    │   ├── logos/
    │   │   ├── mod.rs
    │   │   ├── avs_io.rs             # LogoLookup: airline logos by IATA code, via pics.avs.io
    │   │   └── manufacturer_static.rs # LogoLookup: manufacturer logos, reading local gitignored asset PNGs
    │   └── cache/
    │       ├── mod.rs
    │       └── sqlite.rs             # Cache + RouteCache + AircraftMetadataCache: one local SQLite file (rusqlite, bundled)
    │
    ├── app/
    │   └── mod.rs                    # AircraftStateManager — sole mutable-state owner (AD-2): snapshot,
    │                                  #   DataSourceStatus, ObserverLocationState, LivePollParams, top_routes,
    │                                  #   resolved_metadata, resolved_logos, resolved_manufacturer_logos,
    │                                  #   selected_aircraft, RankedAircraft/ranked_aircraft, the tokio polling
    │                                  #   loop, and the Settings live-reload/persistence entry points
    │
    └── ui/                           # the driving adapter — egui/eframe views
        ├── mod.rs                    # FlightScopeApp (root eframe::App), view switching (List/Compass/FIDS), status banner, panel wiring
        ├── theme.rs                  # DESIGN.md token system: Palette, spacing, rounding, font ids
        ├── main_list.rs              # Main List: ranked aircraft rows, visibility-score sort, click-to-select, resolved identity line
        ├── compass.rs                # Compass View: zoomable rose + plotted aircraft markers + selective commercial-flight labels
        ├── detail.rs                 # Aircraft Detail side panel: resolved registration/manufacturer/type/owner/route
        ├── fids.rs                   # FIDS board: rotating single-aircraft departures-board panel with airline/manufacturer logo
        ├── direction_callout.rs      # shared "Look {direction}, {bearing}°, Elevation {angle}°" component
        ├── confidence_badge.rs       # High/Medium/Low prediction-confidence badge
        └── settings.rs               # Settings panel: live-editable Config surface (location, radius, refresh interval,
                                       #   prediction mode, dark mode, units, live-data provider)
```

## Critical directories

| Path | Purpose |
|---|---|
| `src/domain/` | All physics/scoring math (haversine distance, bearing, elevation angle, ETA, visibility score, delay-compensated position prediction, route-string formatting) and unit conversions. Pure `f64 -> f64`/struct functions, exhaustively unit tested, no dependency on any other module in the project. |
| `src/ports/` | The eight trait boundaries (`LocationSource`, `AircraftProvider`, `Cache`, `RouteLookup`, `RouteCache`, `AircraftMetadataLookup`, `AircraftMetadataCache`, `LogoLookup`) plus their dedicated error enums and the shared `Route`/`AircraftMetadata` data shapes. `domain` and `app` code against these traits, never concrete adapters. |
| `src/adapters/` | Real-world I/O: D-Bus (Geoclue2), raw TCP/JSON (gpsd), HTTPS REST (ADS-B Exchange, OpenSky, adsbdb.com, avs.io), local filesystem (manufacturer logo PNGs), SQLite (local cache). Each submodule only imports `domain`/`ports`. |
| `src/app/` | `AircraftStateManager`: the only place that mutates shared aircraft/location/status/route/metadata/logo state, owns the background tokio polling thread, and is the sole writer for Settings-driven config persistence and live reload. |
| `src/ui/` | egui/eframe rendering. Depends only on `app/`'s public API and `config::Config`/`Units`/`Provider` types (per the Capability→Architecture map, `ui/` is allowed direct `config` access for Settings) — never reaches into `adapters/` or `ports/` directly. |
| `assets/manufacturer-logos/` | Gitignored local asset directory (manufacturer logo PNGs, third-party brand marks not redistributed with the repo); populated by `scripts/fetch-manufacturer-logos.sh`. Absence is a graceful no-op, not an error — the FIDS board falls back to text-only rendering. |

## Entry points

- `src/main.rs::main()` — binary entry point. Loads config synchronously (local file read, safe pre-window), spawns a background OS thread for FR-4 location resolution + starts aircraft polling on success (constructing the `Config`-selected `AircraftProvider`, plus the route/metadata/airline-logo/manufacturer-logo adapters), then hands off to `eframe::run_native`.
- `src/lib.rs` — crate root; re-exports the six top-level modules so `main.rs` and the integration test surface (`#[cfg(test)]` modules throughout) can address them as `flightscope::<module>`.

## Integration points

- `adapters/providers/adsb_exchange.rs` → ADS-B Exchange's `gateway.adsbexchange.com` v2 REST API, authenticated via the `FLIGHTSCOPE_ADSBX_API_KEY` environment variable (never stored in the TOML config). Default provider.
- `adapters/providers/opensky.rs` → OpenSky Network's `opensky-network.org` REST API, OAuth2 client-credentials authenticated via `FLIGHTSCOPE_OPENSKY_API_CLIENT`/`FLIGHTSCOPE_OPENSKY_API_SECRET`. User-selectable alternative provider (Settings).
- `adapters/route/adsbdb.rs` → `api.adsbdb.com`, free/unauthenticated, callsign→route and ICAO-hex→aircraft-metadata lookups.
- `adapters/logos/avs_io.rs` → `pics.avs.io`, free/unauthenticated, airline-IATA-code→logo-PNG lookup.
- `adapters/logos/manufacturer_static.rs` → no live lookup; reads local PNG files from `assets/manufacturer-logos/`, populated by `scripts/fetch-manufacturer-logos.sh` (which itself pulls from Google's public favicon endpoint, `google.com/s2/favicons`, live-verified during that script's creation).
- `adapters/location/geoclue.rs` → the `org.freedesktop.GeoClue2` D-Bus service (session bus), via hand-written `zbus` proxy traits.
- `adapters/location/gpsd.rs` → a local `gpsd` daemon on `127.0.0.1:2947`, plain-JSON TCP protocol.
- `adapters/cache/sqlite.rs` → a local SQLite file at `$XDG_CACHE_HOME/flightscope/cache.db` (aircraft/route/metadata tables).
- `config.rs` → a local TOML file at `$XDG_CONFIG_HOME/flightscope/config.toml`, read once at startup and written back only through `app::AircraftStateManager::persist_config`.
