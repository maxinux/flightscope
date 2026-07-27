# FlightScope — Project Documentation Index

_Generated 2026-07-27 by the `bmad-document-project` workflow (full rescan, deep scan level — refreshes the 2026-07-24 initial scan to cover Epics 5-8: OpenSky provider, route/metadata lookup, FIDS board, airline/manufacturer logo branding)._

👆 **This is the primary entry point for AI-assisted development on this repository.**

## Project Overview

- **Type:** Monolith (single part)
- **Primary Language:** Rust (edition 2024)
- **Architecture:** Layered hexagonal / ports & adapters (`domain` → `ports` ← `adapters`, `app`, `ui`)
- **Size:** 28 source files, ~16,200 lines, 401 passing tests

## Quick Reference

- **Tech Stack:** egui/eframe 0.34.1 + egui_extras (GUI, incl. logo images), tokio 1.53.1 (async polling), reqwest (HTTP: ADS-B Exchange, OpenSky, adsbdb.com, avs.io), zbus (D-Bus/Geoclue2), rusqlite bundled (SQLite cache), serde/toml (config), chrono (time)
- **Entry Point:** `src/main.rs::main()`
- **Architecture Pattern:** Hexagonal, single binary, no client/server split
- **Live-data providers:** ADS-B Exchange (default) or OpenSky Network, user-selectable in Settings
- **Enrichment:** route + aircraft metadata via adsbdb.com, airline logos via pics.avs.io, manufacturer logos via a locally-populated gitignored asset directory (`scripts/fetch-manufacturer-logos.sh`)

## Generated Documentation

- [Project Overview](./project-overview.md)
- [Architecture](./architecture.md)
- [Source Tree Analysis](./source-tree-analysis.md)
- [Component Inventory](./component-inventory.md)
- [Development Guide](./development-guide.md)

_Not generated this pass (not applicable to this project type): API Contracts, Data Models (no exposed API or ORM — `desktop` project type; `requires_api_scan`/`requires_data_models` are both false), Deployment Guide (no CI/CD or packaging manifests found in the repo — see [development-guide.md](./development-guide.md#deployment) for the `Makefile`-based build/install path that exists instead), Contribution Guide (no `CONTRIBUTING.md` exists), Integration Architecture (single-part project, not applicable)._

## Existing Documentation

None found at repo root (no `README.md`, `ARCHITECTURE.md`, `CONTRIBUTING.md`, `API.md`).

## BMAD Method Planning & Story Artifacts

Not duplicated here (owned by the BMAD workflow, not this documentation scan) — see:

- `_bmad-output/planning-artifacts/epics.md` — epic/story definitions
- `_bmad-output/implementation-artifacts/sprint-status.yaml` — current epic/story/retrospective status (Epics 1-8, every story `done` as of this scan)
- `_bmad-output/implementation-artifacts/*.md` — per-story acceptance criteria, dev notes, code-review findings

## Getting Started

1. `cargo build` (or `make release` / `cargo build --release`)
2. Optionally set `FLIGHTSCOPE_ADSBX_API_KEY` (ADS-B Exchange) or `FLIGHTSCOPE_OPENSKY_API_CLIENT`/`FLIGHTSCOPE_OPENSKY_API_SECRET` (OpenSky) for real live-provider data
3. `RUST_LOG=info cargo run` (or `make run`)
4. `cargo test` (or `make test`) to run the full test suite
5. Optional: `./scripts/fetch-manufacturer-logos.sh` to enable the FIDS board's manufacturer-logo fallback for private/GA aircraft

Full detail: [development-guide.md](./development-guide.md).

## Brownfield PRD

When planning new features against this codebase, point the PRD workflow to this file (`docs/index.md`) as its brownfield context input.
