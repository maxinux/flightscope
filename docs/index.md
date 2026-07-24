# FlightScope — Project Documentation Index

_Generated 2026-07-24 by the `bmad-document-project` workflow (deep scan level — every file in `src/` was read)._

👆 **This is the primary entry point for AI-assisted development on this repository.**

## Project Overview

- **Type:** Monolith (single part)
- **Primary Language:** Rust (edition 2024)
- **Architecture:** Layered hexagonal / ports & adapters (`domain` → `ports` ← `adapters`, `app`, `ui`)

## Quick Reference

- **Tech Stack:** egui/eframe 0.34.1 (GUI), tokio 1.53.1 (async polling), reqwest (HTTP), zbus (D-Bus/Geoclue2), rusqlite bundled (SQLite cache), serde/toml (config), chrono (time)
- **Entry Point:** `src/main.rs::main()`
- **Architecture Pattern:** Hexagonal, single binary, no client/server split

## Generated Documentation

- [Project Overview](./project-overview.md)
- [Architecture](./architecture.md)
- [Source Tree Analysis](./source-tree-analysis.md)
- [Component Inventory](./component-inventory.md)
- [Development Guide](./development-guide.md)

_Not generated this pass (not applicable to this project type): API Contracts, Data Models (no exposed API or ORM — `desktop` project type; `requires_api_scan`/`requires_data_models` are both false), Deployment Guide (no CI/CD or packaging manifests found in the repo), Contribution Guide (no `CONTRIBUTING.md` exists), Integration Architecture (single-part project, not applicable)._

## Existing Documentation

None found at repo root (no `README.md`, `ARCHITECTURE.md`, `CONTRIBUTING.md`, `API.md`, or `docs/` content prior to this scan).

## BMAD Method Planning & Story Artifacts

Not duplicated here (owned by the BMAD workflow, not this documentation scan) — see:

- `_bmad-output/planning-artifacts/epics.md` — epic/story definitions
- `_bmad-output/implementation-artifacts/sprint-status.yaml` — current epic/story/retrospective status
- `_bmad-output/implementation-artifacts/*.md` — per-story acceptance criteria, dev notes, code-review findings

## Getting Started

1. `cargo build` (or `cargo build --release`)
2. Optionally set `FLIGHTSCOPE_ADSBX_API_KEY` for real ADS-B Exchange data
3. `RUST_LOG=info cargo run`
4. `cargo test` to run the full test suite

Full detail: [development-guide.md](./development-guide.md).

## Brownfield PRD

When planning new features against this codebase, point the PRD workflow to this file (`docs/index.md`) as its brownfield context input.
