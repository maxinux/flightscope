---
name: FlightScope
type: architecture-spine
purpose: build-substrate
altitude: feature
paradigm: hexagonal (ports & adapters)
scope: FlightScope v1 (MVP) — the whole product, pre-epic-breakdown
status: final
created: 2026-07-21
updated: 2026-07-21
binds: [FR-1, FR-2, FR-3, FR-4, FR-5, FR-6, FR-7, FR-8, FR-9, FR-10, FR-11, FR-12, FR-13, FR-19, FR-20, FR-22]
sources:
  - "{project-root}/_bmad-output/planning-artifacts/prds/prd-FlightScope-2026-07-21/prd.md"
  - "{project-root}/_bmad-output/planning-artifacts/prds/prd-FlightScope-2026-07-21/addendum.md"
  - "{project-root}/_bmad-output/planning-artifacts/ux-designs/ux-FlightScope-2026-07-21/DESIGN.md"
  - "{project-root}/_bmad-output/planning-artifacts/ux-designs/ux-FlightScope-2026-07-21/EXPERIENCE.md"
companions: []
---

# Architecture Spine — FlightScope

## Design Paradigm

**Hexagonal (Ports & Adapters).** The PRD's own proposed pipeline — `Provider → Normalized Aircraft Model → Prediction Engine → Visibility Engine → UI` — is already this shape; this spine formalizes it.

- **`domain/`** — the hexagon core: `NormalizedAircraft`, `PredictionEngine`, `VisibilityScore`. Pure logic, zero I/O, zero knowledge of any specific provider, UI toolkit, or storage engine.
- **`ports/`** — trait definitions the domain and app layer depend on: `AircraftProvider`, `LocationSource`, `Cache`.
- **`adapters/providers/`** — driven adapters implementing `AircraftProvider`: `adsb_exchange.rs`, `opensky.rs`, later `dump1090.rs`.
- **`adapters/location/`** — driven adapters implementing `LocationSource`: `geoclue.rs`, `gpsd.rs`, `manual.rs`.
- **`adapters/cache/`** — driven adapter implementing `Cache`: `sqlite.rs`.
- **`app/`** — the Aircraft State Manager: orchestrates ports into domain, owns the one mutable state snapshot.
- **`ui/`** — the driving adapter: egui/eframe views (Main List, Aircraft Detail, Compass View, Settings), reads app-layer state, never reaches into `adapters/` or `ports/` directly.

## Invariants & Rules

```mermaid
graph LR
  UI["ui/ (egui views)"] --> APP["app/ (Aircraft State Manager)"]
  APP --> DOMAIN["domain/ (pure: scoring, prediction)"]
  APP --> PORTS["ports/ (traits)"]
  PROVADAPT["adapters/providers/*"] -.implements.-> PORTS
  LOCADAPT["adapters/location/*"] -.implements.-> PORTS
  CACHEADAPT["adapters/cache/sqlite"] -.implements.-> PORTS
  PROVADAPT --> DOMAIN
  APP --> PROVADAPT
  APP --> LOCADAPT
  APP --> CACHEADAPT
```

### AD-1 — Dependency direction

- **Binds:** all
- **Prevents:** the UI or an adapter reaching around the core to couple to one provider's raw shape, defeating provider-agnosticism; two provider adapters silently duplicating (and drifting on) the same unit-conversion logic because neither may depend on the other.
- **Rule:** `domain/` depends on nothing else in this project. `adapters/*` depend on `domain/` and `ports/`, never on each other. `ui/` depends only on `app/`'s public state/API — never directly on `adapters/` or `ports/`. Exception: provider-agnostic parsing/unit-conversion helpers (e.g. knots→kt, feet→m) live in `domain/` if genuinely provider-independent, or in a designated `adapters/providers/support.rs` explicitly exempted from the never-depend-on-each-other rule — never duplicated inline per-adapter.

### AD-2 — Single mutable state owner, scoped to aircraft state

- **Binds:** FR-1, FR-2, FR-4, FR-8, FR-9
- **Prevents:** two providers, or the UI, racing to mutate the same aircraft list concurrently; two independently-built features inventing different fallback logic for location/provider failover; three UI surfaces disagreeing on whether the app is currently offline.
- **Rule:** the Aircraft State Manager (`app/`) is the only writer of **aircraft state** — the `NormalizedAircraft` set and its derived scores/predictions — and the sole owner of all source-fallback decisions: `LocationSource` adapters (user coords → Geoclue → GPSD → manual pin, FR-4) and `AircraftProvider` adapters (FR-8 failover) each report their own status via the shared error shape (see Consistency Conventions); `app/` alone decides what to try next. No adapter ever calls a sibling adapter directly. `app/`'s published snapshot also carries one `DataSourceStatus { Live | Stale | Offline }` value, derived once by `app/`; Main List, Compass View, and Aircraft Detail all render their offline/stale banner (EXPERIENCE.md State Patterns) from this single value — never from local per-surface inference. Ephemeral UI-local state (search text, filter selection, expanded panels, in-progress Settings edits) is exempt — that's `ui/`'s own concern; only *committed* state other components must observe (saved filters, notification rules, confirmed Settings changes) flows through `app/`. The UI otherwise only renders a read-only snapshot.

### AD-3 — Provider port is the sole extension point

- **Binds:** FR-6, FR-7, FR-8, FR-21
- **Prevents:** UI or domain code special-casing a specific provider — the vendor lock-in the PRD explicitly rejects.
- **Rule:** every aircraft data source, commercial API or local SDR (`dump1090`), implements `AircraftProvider`. No provider-identity branching exists outside that provider's own adapter module.

### AD-4 — Scoring and prediction are pure domain functions with a pinned return shape

- **Binds:** FR-2, FR-9, FR-10, FR-11, FR-12
- **Prevents:** ranking or prediction logic being duplicated (and drifting) between UI code and provider adapters; the FR-9–11 (prediction) and FR-12–13 (direction assistance) implementations independently choosing incompatible result shapes for the same `app/` snapshot to hold.
- **Rule:** `VisibilityScore` and `PredictionEngine` take `NormalizedAircraft` + observer state as input — no I/O, no provider awareness, callable identically from tests, UI, or a future headless mode. `PredictionEngine::predict` returns a `Prediction` companion type (predicted position, bearing, elevation, ETA, confidence) — it never mutates or re-wraps `NormalizedAircraft` itself. `app/` joins a `Prediction` to its matching `NormalizedAircraft` by ICAO Hex when building the UI snapshot; no other component performs this join.

### AD-5 — Async I/O never blocks the render loop

- **Binds:** FR-1 (live refresh), Cross-Cutting NFRs (PRD §7 performance targets)
- **Prevents:** a stalled provider network call freezing the UI.
- **Rule:** `tokio` owns provider I/O and the refresh loop. `egui`'s render loop never `.await`s a network call directly; the app layer hands the UI a snapshot (channel or shared state), not a future.

### AD-6 — Cache accessed only through its port, snapshot-shaped, own error type

- **Binds:** FR-19, FR-20
- **Prevents:** SQLite schema knowledge duplicated in two places with drifting read/write assumptions; two implementers picking incompatible shapes (e.g. one a latest-snapshot table, one a time-series log) for the same port; cache failures being handled inconsistently because they were mistaken for provider errors.
- **Rule:** SQLite is reached only via the `Cache` port from `app/`. Providers never write to SQLite directly; the UI never reads it directly. The `Cache` port is **latest-snapshot-shaped only** — one row per entity (aircraft metadata, airline, airport), upsert semantics — never a time-series/track log; PRD Non-Goals explicitly excludes a historical tracking service, and FR-9's trajectory prediction only ever needs the *last known* position/velocity/heading, not history. Cache failures surface as their own `CacheError` type, distinct from `ProviderError` — `app/` handles the two independently, never assumes one covers the other.

### AD-7 — Config is parsed once, mutated through one owner

- **Binds:** FR-22
- **Prevents:** components independently re-parsing the TOML file and drifting on defaults; `ui/settings.rs` and provider/location adapters disagreeing on whether a live Settings change takes effect immediately or requires a restart.
- **Rule:** the TOML config file is read once at startup into a typed `Config` struct. Mutation follows the same single-writer pattern as AD-2: `ui/settings.rs` never writes the TOML file or a shared `Config` value directly — a confirmed Settings change flows through `app/`, which is the sole writer, updates the in-memory `Config`, and pushes it to subscribed adapters (a reload signal, not a one-time copy at construction). `app/` also owns whether/when the change is persisted back to the TOML file. No component re-reads the raw file itself after startup.

## Consistency Conventions

| Concern | Convention |
| --- | --- |
| Naming (entities, files, interfaces, events) | Domain type is `NormalizedAircraft` everywhere (matches PRD/UX Glossary term "Aircraft") — no per-adapter renaming. Provider adapter files are named for their source (`adsb_exchange.rs`), not generically (`provider1.rs`). |
| Data & formats (ids, dates, error shapes) | Aircraft identity is ICAO Hex (string). Timestamps are UTC, `chrono::DateTime<Utc>` `[ASSUMPTION: chrono spot-checked current/maintained; not in the PRD's proposed stack — confirm or swap for `time`.]`. Provider adapters implement a shared `ProviderError` enum (`Unavailable`, `RateLimited`, `MalformedResponse`); the cache adapter has its own, separate `CacheError` (AD-6) — the two are never conflated, so `app/`'s error handling for "a data source failed" (AD-2) and "the cache failed" stay distinguishable. |
| State & cross-cutting (mutation, errors, logging, config) | All mutation flows through `app/` (AD-2). Logging: `tracing` crate `[ASSUMPTION: not in PRD's proposed stack — added as the de facto standard for a tokio-based app; confirm or swap.]`, local-file sink only — no phone-home, per PRD §7 Privacy. |

## Stack

| Name | Version |
| --- | --- |
| Rust | 2024 edition — greenfield, no legacy code to constrain it; `cargo new` on a current toolchain defaults here |
| egui / eframe | 0.35.x — scaffold from official [`eframe_template`](https://github.com/emilk/eframe_template), kept in lockstep with egui releases |
| tokio | 1.53.x, async runtime for provider I/O + refresh loop |
| reqwest | 0.13.x, HTTP client for provider adapters |
| serde (+ serde_json) | 1.x, API payload + config (de)serialization |
| toml | 1.1.x, config file format |
| rusqlite | 0.40.x (pre-1.0, API can shift on minor bumps — pin the exact patch in `Cargo.lock`) — chosen over `sqlx` for this project: synchronous is fine for a single-user desktop app, avoids sqlx's async-pool overhead this app doesn't need, and FlightScope only ever targets SQLite (sqlx's multi-database support is unused surface area) |
| zbus | 5.x, pure-Rust D-Bus, no C/glib bindings — talk to Geoclue2 directly via a hand-written `#[proxy]` trait (zbus's own client guide documents this exact Geoclue2 pattern), **not** the `geoclue-zbus` wrapper crate: that crate is abandoned (no release since Jan 2022, still pinned to zbus's old major-2 API) and would fight the rest of this stack rather than help it |
| chrono | current, spot-checked actively maintained (confirm or swap for `time`) — `[ASSUMPTION: not in the PRD's proposed stack, added for timestamp handling]` |
| tracing | current, spot-checked actively maintained — `[ASSUMPTION: not in the PRD's proposed stack, added as the logging façade]` |

## Structural Seed

```text
flightscope/
  domain/          # pure: NormalizedAircraft, PredictionEngine, VisibilityScore — zero I/O
  ports/           # AircraftProvider, LocationSource, Cache traits
  adapters/
    providers/     # adsb_exchange.rs, opensky.rs, (later) dump1090.rs
    location/      # geoclue.rs, gpsd.rs, manual.rs
    cache/         # sqlite.rs
  app/             # Aircraft State Manager — orchestrates ports, owns the mutable snapshot
  ui/              # egui/eframe: main_list.rs, detail.rs, compass.rs, settings.rs
  config.rs        # typed Config struct, parsed once from TOML (AD-7)
```

### Deployment & Environments

No backend, no server, no staging/prod split — the only "production environment" is the end user's own Linux desktop, across whichever of the seven target Wayland compositors (PRD §6) they run. External providers (ADS-B Exchange, OpenSky, FlightAware) are third-party-hosted; nothing here to provision. The optional local-SDR path (`dump1090`, v0.2+) is user-owned hardware, not project infrastructure. Distribution is a single native binary per packaging target (Flatpak, AppImage, native distro packages — PRD §6); no CI/CD pipeline is architecturally required for a hobby project, though one may be added later purely for build convenience. No telemetry and no error-reporting service (PRD §7 Privacy) — crash/error logs stay local via `tracing`'s file sink, never transmitted.

## Capability → Architecture Map

| Capability / Area | Lives in | Governed by |
| --- | --- | --- |
| Aircraft Discovery & Identification (FR-1–FR-3) | `app/`, `ui/main_list.rs`, `ui/detail.rs` | AD-2, AD-4 |
| Location & Detection Radius (FR-4, FR-5) | `adapters/location/*`, `config.rs` | AD-2 (fallback ownership), AD-7 |
| Multi-Provider Data & Resilience (FR-6–FR-8) | `ports/AircraftProvider`, `adapters/providers/*` | AD-1, AD-2 (failover ownership), AD-3 |
| Trajectory Prediction (FR-9–FR-11) | `domain/PredictionEngine` | AD-4 |
| Spotting / Direction Assistance (FR-12, FR-13) | `domain/` (elevation/bearing calc), `ui/detail.rs`, `ui/compass.rs` | AD-4 |
| Local Cache & Offline Support (FR-19, FR-20) | `ports/Cache`, `adapters/cache/sqlite.rs` | AD-6 |
| Settings & Configuration (FR-22) | `config.rs`, `ui/settings.rs` | AD-7 |

## Deferred

- **Visibility Score exact weight formula** — PRD FR-2 already names this architecture's job; AD-4 fixes *where* it lives (a pure, swappable domain function) and its signature, but the actual weight values are left tunable, not fixed by this spine.
- **Prediction Engine "Advanced" (turn-aware) and "Future" (wind-correction) modes** — PRD-deferred to v0.2+; `PredictionEngine`'s pure-function shape (AD-4) doesn't need to change to add them later.
- **`dump1090` local-SDR provider implementation** — PRD-deferred to v0.2+; architecturally already covered by AD-3 (just another `AircraftProvider`), nothing further to decide here.
- **Map View, Search & Filters, Notifications (FR-14–FR-18)** — PRD-deferred to v0.2+; not yet mapped to modules since their shape isn't settled. Any future data-source-shaped capability follows AD-3; anything else lives in `app/`/`ui/`.
- **Exact egui widget-level layout** — owned by `DESIGN.md`/`EXPERIENCE.md`/the mockups, not this spine.
- **Provider adapter rate-limit/backoff strategy per source** — each adapter's own concern (`ProviderError::RateLimited` is the shared shape per Consistency Conventions; the retry/backoff policy behind it is implementation detail, not an invariant two adapters could clash on).
- **Async runtime flavor** (`tokio` current-thread vs multi-thread) — an implementation tuning choice, not structural; either satisfies AD-5.
- **Aircraft photo source (FR-3, optional)** — no photo provider named or specified anywhere in the PRD. If added, it follows the same driven-adapter pattern as any other external data source (a new port, not a special case) per AD-1/AD-3.
- **Test framework/coverage strategy** — left to standard `cargo test` + `#[test]` on `domain/` functions, which AD-4's purity rule makes trivial to test in isolation. No CI gate required for a hobby project (see Deployment & Environments); revisit only if the project gains contributors.
- **Cache schema evolution/migration** — v1 ships a single fixed SQLite schema (AD-6); no migration strategy is defined since there's nothing to migrate from yet. Revisit before the schema's first breaking change.
