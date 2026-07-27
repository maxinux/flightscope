# Development Guide

_Generated 2026-07-27 by the `bmad-document-project` deep scan (full rescan — refreshes the 2026-07-24 initial scan to cover Epics 5-8, the Makefile, and the manufacturer-logo fetch script)._

## Prerequisites

- **Rust** — edition 2024 (see `Cargo.toml`); install/update via `rustup`.
- **Linux with a D-Bus session bus** — the app targets native Linux/Wayland. `adapters/location/geoclue.rs` requires `org.freedesktop.GeoClue2` to be reachable on the session bus for that fallback tier to succeed (its absence is handled gracefully, not required for the app to run).
- **A SQLite build toolchain is NOT required** — `rusqlite` is used with the `bundled` feature, so SQLite is compiled in; no system `libsqlite3` dependency.
- **Optional: `gpsd`** running on `127.0.0.1:2947` if you want to exercise the third location fallback tier.
- **Optional live-data provider credentials** — without either set, `AircraftProvider::fetch` for the selected provider always returns `ProviderError::Unavailable` (logged once at startup), so aircraft polling will never populate real data, though the app itself still runs:
  - **`FLIGHTSCOPE_ADSBX_API_KEY`** — for ADS-B Exchange (the default provider).
  - **`FLIGHTSCOPE_OPENSKY_API_CLIENT`** / **`FLIGHTSCOPE_OPENSKY_API_SECRET`** — for OpenSky Network (OAuth2 client-credentials; select it in Settings, or set `provider = "opensky"` in `config.toml`).
- **No credentials needed** for route/metadata (adsbdb.com) or airline logo (pics.avs.io) lookups — both are free and unauthenticated. A failed/unresolved lookup for either is a normal, expected outcome (logged at debug level), never a hard failure.
- **Optional: run `scripts/fetch-manufacturer-logos.sh`** to populate the gitignored `assets/manufacturer-logos/` directory, so the FIDS board's manufacturer-logo fallback (for private/GA aircraft with no resolved airline) has something to resolve. Requires network access to `google.com/s2/favicons`; safe to skip — the fallback then simply resolves nothing, same as an unresolved airline logo already does.

## Build

```sh
cargo build            # debug
cargo build --release  # release (opt-level 2 for dependencies is pre-configured in [profile.dev.package."*"])
```

A `Makefile` wraps the common commands (`make help` lists all targets):

```sh
make build      # cargo build
make release     # cargo build --release
make run          # RUST_LOG=info cargo run
make run-debug    # RUST_LOG=debug cargo run
make test         # cargo test
make test-lib     # cargo test --lib
make fmt          # cargo fmt
make fmt-check    # cargo fmt --check
make clippy       # cargo clippy --all-targets
make lint         # fmt-check + clippy
make ci           # lint + test — the full local gate
make clean        # cargo clean
make install       # release build, then installs the binary to ~/.local/bin
make uninstall     # removes it from ~/.local/bin
```

## Run

```sh
RUST_LOG=info cargo run    # or: make run
# or, for verbose adapter-level diagnostics (location fallback attempts, provider fetch failures, cache errors,
# route/metadata/logo lookup outcomes):
RUST_LOG=debug cargo run   # or: make run-debug
```

Logging goes to stderr via `env_logger` (initialized first thing in `main()`). There is no `--help`/CLI flag surface — all runtime configuration is either an environment variable (API credentials, see Prerequisites) or the TOML config file described below.

### Config and cache file locations (XDG)

Both are resolved the same way (`$XDG_*_HOME` if set, else `$HOME/.config` or `$HOME/.cache`):

- Config: `$XDG_CONFIG_HOME/flightscope/config.toml` (`config::default_config_path`)
- Cache DB: `$XDG_CACHE_HOME/flightscope/cache.db` (`adapters::cache::sqlite::default_cache_db_path`) — holds the aircraft snapshot cache, the route cache, and the aircraft metadata cache (three tables, one file).

A missing config file is not an error — `Config::load` falls back to `Config::default()` (50km radius, 300s refresh, Estimated prediction mode, dark mode, Imperial units, ADS-B Exchange provider, no manual location). An invalid `detection_radius_km` or `refresh_interval_s` in an otherwise-valid file recovers just that one field to its default rather than discarding the whole file (see `main::load_config_or_default`).

To point the app at an isolated sandbox (e.g. for manual testing without touching your real config/cache), override both XDG vars:

```sh
XDG_CONFIG_HOME=/tmp/fs-config XDG_CACHE_HOME=/tmp/fs-cache RUST_LOG=debug cargo run
```

## Test

```sh
cargo test        # or: make test
cargo test --lib  # or: make test-lib (skip integration/doc tests)
```

401 tests as of this scan, all in inline `#[cfg(test)] mod tests` blocks. Testing conventions established across the codebase:

- **Pure `domain/` functions** are exhaustively unit tested with hand-computed/independently-derived expected values (not just re-running the formula under test).
- **Adapters with real I/O that can't be meaningfully unit tested** (`adapters/location/geoclue.rs`'s live D-Bus calls, the live HTTPS calls in `adapters/providers/{adsb_exchange,opensky}.rs`, `adapters/route/adsbdb.rs`, `adapters/logos/avs_io.rs`) isolate that I/O to a narrow function and rely on manual verification instead; everything else in those files (parsing, error mapping, pure helpers) is still unit tested. Several of these adapters' doc comments cite the exact live `curl`/response evidence gathered when the endpoint shape was first verified.
- **`adapters/cache/sqlite.rs`** is the exception to the above carve-out: `rusqlite::Connection::open_in_memory()` gives it a first-class in-memory testing mode, so it's held to the same thorough bar as `domain/`.
- **`adapters/logos/manufacturer_static.rs`** reads local files, so it's fully unit tested too (no network I/O to carve out).
- **`app/mod.rs`** tests the background polling loop end-to-end using hand-rolled test doubles (`FakeProvider`, `CallCountedProvider`, `ArgRecordingProvider`, `NoOpCache`/`NoOpRouteLookup`/`NoOpLogoLookup`, `RecordingCache`, `FailingCache`, `SeededCache`, `FakeLogoLookup`, `AlwaysFailsLogoLookup`) and a `wait_until` polling helper (since the loop runs on a real background thread/tokio runtime, not a mocked clock).
- **`ui/*.rs`** widget tests use `egui::__run_test_ui` for render-smoke tests, and a `simulate_click`/`simulate_tab_click`-style helper (synthetic hover → press → release, or type → Enter, frames on one `egui::Context`) for real click/type-interaction tests. Several return the widget's own `egui::Response`/painted rect purely so layout regressions (e.g. a `Frame` not actually stretching to its available width) are directly assertable rather than only catchable by eyeballing a screenshot.

Run a single module's tests, e.g.:

```sh
cargo test --lib domain::
cargo test --lib app::
cargo test --lib ui::fids::
```

## Lint / format

```sh
cargo fmt --check     # or: make fmt-check
cargo clippy --all-targets   # or: make clippy
# or both together:
make lint
```

Both `lib.rs` and `main.rs` set `#![warn(clippy::all, rust_2018_idioms)]`. Several functions carry a one-line `#[allow(clippy::too_many_arguments)]` with an inline justification comment (`app::AircraftStateManager::start_polling`, `ui::main_list::render`, `ui::compass::render`, `ui::detail::render`, `ui::fids::render`/`render_board_entry`, `ui::FlightScopeApp::new`) — this is a deliberate, disclosed precedent in this codebase, not an oversight to "fix" by blanket-refactoring into params structs.

## Common development tasks

- **Add a new `LocationSource`**: implement the `ports::LocationSource` trait in a new file under `src/adapters/location/`, add it to the `sources` vec `main::build_sources` constructs (order matters — it's tried in that priority order), and add a `mod` declaration to `src/adapters/location/mod.rs`.
- **Add a new `AircraftProvider`**: implement `ports::AircraftProvider` under `src/adapters/providers/` (see `opensky.rs` for a second real example alongside `adsb_exchange.rs`); note `AircraftStateManager::start_polling` is generic over a single `P: AircraftProvider` per call (branched on `Config::provider` at the `main.rs` call site — no runtime failover chain like `LocationSource`'s `Vec<Box<dyn LocationSource>>`).
- **Add a new `RouteLookup`/`AircraftMetadataLookup`/`LogoLookup` adapter**: implement the relevant trait(s) under `src/adapters/route/` or `src/adapters/logos/` (a single adapter can implement more than one trait, as `AdsbdbSource` does for both route and metadata); wire it into `AircraftStateManager::start_polling`'s generic parameters and the `main.rs` construction call. `LogoLookup` is intentionally generic over its key string (airline IATA code for `AvsIoSource`, manufacturer name for `StaticManufacturerLogoSource`) — a new logo source doesn't need a new trait, just a new key domain.
- **Add a new domain calculation**: add a pure function to `src/domain/mod.rs`; it must not depend on `ports`, `adapters`, `app`, `config`, or `ui` (AD-1).
- **Add a new Settings field**: extend `config::Config` (with `#[serde(default)]`-compatible field-level defaulting), add a validated row in `ui/settings.rs` (reuse `numeric_row`/`enum_row<T>` where the field fits their shape), and thread it through `app::LivePollParams`/`AircraftStateManager::apply_settings_change` if it's polling-relevant.
- **Populate manufacturer logos locally**: run `./scripts/fetch-manufacturer-logos.sh` — edit its hardcoded manufacturer→domain table to add coverage for a manufacturer not already listed (the key on the left must match what `adapters::logos::manufacturer_static::manufacturer_logo_key` produces for that manufacturer's typical resolved name).

## Deployment

Still no CI/CD pipeline, Dockerfile, or packaging config exists in this repository — this remains a native single-binary Linux desktop app distributed by building from source. `make install` builds a release binary and installs it to `~/.local/bin` (`make uninstall` removes it); there is still no `.github/workflows/`, `docker-compose.yml`, or `flatpak`/`snap`/`AppImage` manifest.

## Contribution guidelines

No `CONTRIBUTING.md` exists in this repository. The project is developed via the BMAD Method workflow (`_bmad-output/implementation-artifacts/`), with story files documenting acceptance criteria, tasks, dev notes, and code-review findings per feature — see `_bmad-output/implementation-artifacts/sprint-status.yaml` for current story/epic status.
