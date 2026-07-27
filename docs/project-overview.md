# Project Overview

_Generated 2026-07-27 by the `bmad-document-project` deep scan (full rescan — refreshes the 2026-07-24 initial scan to cover Epics 5-8)._

## What it is

**FlightScope** is a local-first, native Linux/Wayland desktop application for aircraft spotting. It shows nearby aircraft ranked by how visible/identifiable they'd realistically be to a spotter standing at the observer's location — not just raw distance — plus direction assistance (bearing/elevation), a zoomable compass view, delay-compensated position prediction for stale data, offline/cache-fallback resilience, a resolved-route/metadata-enriched aircraft detail pane, a rotating FIDS-style single-aircraft departures board with airline/manufacturer logo branding, and live-editable settings (including a choice of live-data provider).

## Repository structure

- **Type**: Monolith, single part.
- **Primary language**: Rust (edition 2024).
- **Architecture**: Hexagonal / ports & adapters, 5 layers (`domain`, `ports`, `adapters`, `app`, `ui`) plus a standalone `config` module. See [architecture.md](./architecture.md).
- **Size**: 28 source files, ~16,200 lines (`src/`), 401 passing tests as of this scan.

## Quick reference

- **Tech stack**: egui/eframe + egui_extras (GUI, incl. logo image rendering), tokio (async polling), reqwest (HTTP: ADS-B Exchange, OpenSky, adsbdb.com, avs.io, Google favicons), zbus (D-Bus/Geoclue2), rusqlite (bundled SQLite cache), serde/toml (config), chrono (timestamps). Full table: [architecture.md](./architecture.md#technology-stack).
- **Entry point**: `src/main.rs::main()`.
- **Architecture pattern**: Layered hexagonal, single binary, no client/server split.
- **Live data providers**: ADS-B Exchange (default) or OpenSky Network, user-selectable in Settings.
- **Enrichment sources**: adsbdb.com (route + aircraft metadata lookup, free/unauthenticated), pics.avs.io (airline logos), a local gitignored asset directory populated by `scripts/fetch-manufacturer-logos.sh` (manufacturer logos for private/GA aircraft).

## How it's built (BMAD Method)

This project is developed epic-by-epic/story-by-story via the BMAD Method workflow. As of this scan, every story below is `done`:

- **Epic 1** — Core spotting experience (project scaffold, location sourcing, live aircraft data, ranked list, detail pane).
- **Epic 2** — Direction/orientation assistance (bearing/elevation callouts, compass view).
- **Epic 3** — Data reliability (trajectory prediction, confidence mode, local metadata cache, provider-failure resilience, offline degradation).
- **Epic 4** — Settings & live configuration.
- **Epic 5** — OpenSky Network as a second, user-selectable live-data provider (OAuth2 client-credentials auth), with provider-aware refresh-interval bounds.
- **Epic 6** — Route lookup + local route cache (adsbdb.com), and the FIDS Top-5 flight board.
- **Epic 7** — Aircraft metadata lookup + local metadata cache (adsbdb.com), selection-aware resolution wired into the Detail pane, enriched Main List rows, and the FIDS board's rotating single-aircraft-at-a-time redesign.
- **Epic 8** — Polish pass: FIDS visual redesign with airline branding (logos), consistent Main List row width, Compass View zoom + selective commercial flight labels, unit-aware detection radius, a Settings refresh-interval persistence fix, a full-window FIDS layout fix, and a manufacturer-logo fallback for private/GA aircraft.

Story files with full acceptance criteria, dev notes, and code-review findings live under `_bmad-output/implementation-artifacts/`; current status is tracked in `_bmad-output/implementation-artifacts/sprint-status.yaml`.

## Links to detailed docs

- [Architecture](./architecture.md) — tech stack, hexagonal layering, architecture decisions (AD-1..AD-7), data flow, testing strategy.
- [Source Tree Analysis](./source-tree-analysis.md) — annotated directory tree, critical directories, entry/integration points.
- [Component Inventory](./component-inventory.md) — every `ui/` component, its purpose, and its dependencies.
- [Development Guide](./development-guide.md) — build/run/test/lint commands, config/cache file locations, common dev tasks, the Makefile.

## Getting started

1. `cargo build` (or `make release` / `cargo build --release`).
2. Optionally set `FLIGHTSCOPE_ADSBX_API_KEY` (ADS-B Exchange) or `FLIGHTSCOPE_OPENSKY_API_CLIENT`/`FLIGHTSCOPE_OPENSKY_API_SECRET` (OpenSky) to get real aircraft data — without either, the app runs but polling always reports `Unavailable` for whichever provider is selected in Settings.
3. `RUST_LOG=info cargo run` (or `make run`).
4. On first run, no `config.toml` exists yet — the app falls back to defaults (50 km radius, dark mode, Imperial units, ADS-B Exchange provider) and resolves your location via the manual → Geoclue2 → gpsd fallback chain.
5. Optional: run `scripts/fetch-manufacturer-logos.sh` to populate `assets/manufacturer-logos/` (gitignored) so private/GA aircraft on the FIDS board show a manufacturer logo instead of text-only.

See [development-guide.md](./development-guide.md) for full detail, including how to sandbox config/cache locations for testing.
