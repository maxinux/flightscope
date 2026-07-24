# Project Overview

_Generated 2026-07-24 by the `bmad-document-project` deep scan._

## What it is

**FlightScope** is a local-first, native Linux/Wayland desktop application for aircraft spotting. It shows nearby aircraft ranked by how visible/identifiable they'd realistically be to a spotter standing at the observer's location — not just raw distance — plus direction assistance (bearing/elevation), a compass view, delay-compensated position prediction for stale data, and offline/cache-fallback resilience.

## Repository structure

- **Type**: Monolith, single part.
- **Primary language**: Rust (edition 2024).
- **Architecture**: Hexagonal / ports & adapters, 5 layers (`domain`, `ports`, `adapters`, `app`, `ui`) plus a standalone `config` module. See [architecture.md](./architecture.md).

## Quick reference

- **Tech stack**: egui/eframe (GUI), tokio (async polling), reqwest (HTTP), zbus (D-Bus/Geoclue2), rusqlite (bundled SQLite cache), serde/toml (config), chrono (timestamps). Full table: [architecture.md](./architecture.md#technology-stack).
- **Entry point**: `src/main.rs::main()`.
- **Architecture pattern**: Layered hexagonal, single binary, no client/server split.

## How it's built (BMAD Method)

This project is developed epic-by-epic/story-by-story via the BMAD Method workflow. As of this scan:

- **Epic 1** — Core spotting experience (project scaffold, location sourcing, live aircraft data, ranked list, detail pane). All 5 stories `done`.
- **Epic 2** — Direction/orientation assistance (bearing/elevation callouts, compass view). Both stories `done`.
- **Epic 3** — Data reliability (trajectory prediction, confidence mode, local metadata cache, provider-failure resilience, offline degradation). All 5 stories `done`.
- **Epic 4** — Settings & live configuration. Its 1 story `done`.

Story files with full acceptance criteria, dev notes, and code-review findings live under `_bmad-output/implementation-artifacts/`; current status is tracked in `_bmad-output/implementation-artifacts/sprint-status.yaml`.

## Links to detailed docs

- [Architecture](./architecture.md) — tech stack, hexagonal layering, architecture decisions (AD-1..AD-7), data flow, testing strategy.
- [Source Tree Analysis](./source-tree-analysis.md) — annotated directory tree, critical directories, entry/integration points.
- [Component Inventory](./component-inventory.md) — every `ui/` component, its purpose, and its dependencies.
- [Development Guide](./development-guide.md) — build/run/test/lint commands, config/cache file locations, common dev tasks.

## Getting started

1. `cargo build` (or `cargo build --release`).
2. Optionally set `FLIGHTSCOPE_ADSBX_API_KEY` to get real aircraft data from ADS-B Exchange (without it, the app runs but polling always reports `Unavailable`).
3. `RUST_LOG=info cargo run`.
4. On first run, no `config.toml` exists yet — the app falls back to defaults (50 km radius, dark mode, Imperial units) and resolves your location via the manual → Geoclue2 → gpsd fallback chain.

See [development-guide.md](./development-guide.md) for full detail, including how to sandbox config/cache locations for testing.
