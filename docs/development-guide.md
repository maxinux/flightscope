# Development Guide

_Generated 2026-07-24 by the `bmad-document-project` deep scan._

## Prerequisites

- **Rust** — edition 2024 (see `Cargo.toml`); install/update via `rustup`.
- **Linux with a D-Bus session bus** — the app targets native Linux/Wayland. `adapters/location/geoclue.rs` requires `org.freedesktop.GeoClue2` to be reachable on the session bus for that fallback tier to succeed (its absence is handled gracefully, not required for the app to run).
- **A SQLite build toolchain is NOT required** — `rusqlite` is used with the `bundled` feature, so SQLite is compiled in; no system `libsqlite3` dependency.
- **Optional: `gpsd`** running on `127.0.0.1:2947` if you want to exercise the third location fallback tier.
- **Optional: `FLIGHTSCOPE_ADSBX_API_KEY`** environment variable — without it, `AdsbExchangeSource::fetch` always returns `ProviderError::Unavailable` (logged once at startup), so aircraft polling will never populate real data, though the app itself still runs.

## Build

```sh
cargo build            # debug
cargo build --release  # release (opt-level 2 for dependencies is pre-configured in [profile.dev.package."*"])
```

## Run

```sh
RUST_LOG=info cargo run
# or, for verbose adapter-level diagnostics (location fallback attempts, provider fetch failures, cache errors):
RUST_LOG=debug cargo run
```

Logging goes to stderr via `env_logger` (initialized first thing in `main()`). There is no `--help`/CLI flag surface — all runtime configuration is either the `FLIGHTSCOPE_ADSBX_API_KEY` env var or the TOML config file described below.

### Config and cache file locations (XDG)

Both are resolved the same way (`$XDG_*_HOME` if set, else `$HOME/.config` or `$HOME/.cache`):

- Config: `$XDG_CONFIG_HOME/flightscope/config.toml` (`config::default_config_path`)
- Cache DB: `$XDG_CACHE_HOME/flightscope/cache.db` (`adapters::cache::sqlite::default_cache_db_path`)

A missing config file is not an error — `Config::load` falls back to `Config::default()` (50km radius, 300s refresh, Estimated prediction mode, dark mode, Imperial units, ADS-B Exchange provider, no manual location). An invalid `detection_radius_km` or `refresh_interval_s` in an otherwise-valid file recovers just that one field to its default rather than discarding the whole file (see `main::load_config_or_default`).

To point the app at an isolated sandbox (e.g. for manual testing without touching your real config/cache), override both XDG vars:

```sh
XDG_CONFIG_HOME=/tmp/fs-config XDG_CACHE_HOME=/tmp/fs-cache RUST_LOG=debug cargo run
```

## Test

```sh
cargo test
```

Every module carries an inline `#[cfg(test)] mod tests` block. Testing conventions established across the codebase:

- **Pure `domain/` functions** are exhaustively unit tested with hand-computed/independently-derived expected values (not just re-running the formula under test).
- **Adapters with real I/O that can't be meaningfully unit tested** (`adapters/location/geoclue.rs`'s live D-Bus calls, `adapters/providers/adsb_exchange.rs`'s live HTTPS calls) isolate that I/O to a narrow `fetch_inner`/similar function and rely on manual verification instead; everything else in those files (parsing, error mapping, pure helpers) is still unit tested.
- **`adapters/cache/sqlite.rs`** is the exception to the above carve-out: `rusqlite::Connection::open_in_memory()` gives it a first-class in-memory testing mode, so it's held to the same thorough bar as `domain/`.
- **`app/mod.rs`** tests the background polling loop end-to-end using hand-rolled test doubles (`FakeProvider`, `CallCountedProvider`, `ArgRecordingProvider`, `NoOpCache`, `RecordingCache`, `FailingCache`, `SeededCache`) and a `wait_until` polling helper (since the loop runs on a real background thread/tokio runtime, not a mocked clock).
- **`ui/*.rs`** widget tests use `egui::__run_test_ui` for render-smoke tests, and a `simulate_click`/`simulate_tab_click`-style helper (synthetic hover → press → release frames on one `egui::Context`) for real click-interaction tests.

Run a single module's tests, e.g.:

```sh
cargo test --lib domain::
cargo test --lib app::
```

## Lint / format

```sh
cargo fmt --check
cargo clippy --all-targets
```

Both `lib.rs` and `main.rs` set `#![warn(clippy::all, rust_2018_idioms)]`. Several functions carry a one-line `#[allow(clippy::too_many_arguments)]` with an inline justification comment (`app::start_polling`'s pre-Story-4.1 signature, `ui::main_list::render`, `ui::compass::render`, `ui::detail::render`, `ui::FlightScopeApp::new`) — this is a deliberate, disclosed precedent in this codebase, not an oversight to "fix" by blanket-refactoring into params structs.

## Common development tasks

- **Add a new `LocationSource`**: implement the `ports::LocationSource` trait in a new file under `src/adapters/location/`, add it to the `sources` vec `main::build_sources` constructs (order matters — it's tried in that priority order), and add a `mod` declaration to `src/adapters/location/mod.rs`.
- **Add a new `AircraftProvider`**: implement `ports::AircraftProvider` under `src/adapters/providers/`; note `AircraftStateManager::start_polling` is currently generic over a single `P: AircraftProvider` (no runtime failover chain like `LocationSource`'s `Vec<Box<dyn LocationSource>>` — see architecture notes on why).
- **Add a new domain calculation**: add a pure function to `src/domain/mod.rs`; it must not depend on `ports`, `adapters`, `app`, `config`, or `ui` (AD-1).
- **Add a new Settings field**: extend `config::Config` (with `#[serde(default)]`-compatible field-level defaulting), add a validated row in `ui/settings.rs`, and thread it through `app::LivePollParams`/`AircraftStateManager::apply_settings_change` if it's polling-relevant.

## Deployment

No CI/CD pipeline, Dockerfile, or packaging config exists in this repository yet — this is a native single-binary Linux desktop app distributed by building from source (`cargo build --release` → `target/release/flightscope`). No `.github/workflows/`, no `docker-compose.yml`, no `flatpak`/`snap`/`AppImage` manifests are present as of this scan.

## Contribution guidelines

No `CONTRIBUTING.md` exists in this repository. The project is developed via the BMAD Method workflow (`_bmad-output/implementation-artifacts/`), with story files documenting acceptance criteria, tasks, dev notes, and code-review findings per feature — see `_bmad-output/implementation-artifacts/sprint-status.yaml` for current story/epic status.
