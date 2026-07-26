---
stepsCompleted: [1, 2, 3]
inputDocuments:
  - "{project-root}/_bmad-output/planning-artifacts/prds/prd-FlightScope-2026-07-21/prd.md"
  - "{project-root}/_bmad-output/planning-artifacts/prds/prd-FlightScope-2026-07-21/addendum.md"
  - "{project-root}/_bmad-output/planning-artifacts/architecture/architecture-FlightScope-2026-07-21/ARCHITECTURE-SPINE.md"
  - "{project-root}/_bmad-output/planning-artifacts/ux-designs/ux-FlightScope-2026-07-21/DESIGN.md"
  - "{project-root}/_bmad-output/planning-artifacts/ux-designs/ux-FlightScope-2026-07-21/EXPERIENCE.md"
---

# FlightScope - Epic Breakdown

## Overview

This document provides the complete epic and story breakdown for FlightScope, decomposing the requirements from the PRD, UX Design, and Architecture into implementable stories.

## Requirements Inventory

### Functional Requirements

**MVP (v0.1) scope:**

FR1: User can view all aircraft currently within their configured Detection Radius, sorted by Visibility Score (not raw distance).
FR2: System computes a Visibility Score per aircraft from distance, altitude, bearing, heading-toward-observer, a brightness estimate, and Data Age, and uses it as the sole sort key for FR1.
FR3: User can select any aircraft to see registration, owner, manufacturer, aircraft type, operator, origin, destination, distance, bearing, altitude, speed, heading, vertical speed, ETA overhead, Data Age, and (optionally, when available) a photo.
FR4: System determines observer location using, in priority order: (1) user-entered coordinates, (2) Geoclue, (3) GPSD, (4) manual pin on a map.
FR5: User can set Detection Radius (e.g. 5/10/25/50/100/200 km presets or a custom value) and observer altitude.
FR6: System fetches aircraft data through a provider abstraction such that adding, removing, or switching a data Provider requires no UI changes.
FR7: System ships with at least one working Provider at v0.1 (ADS-B Exchange primary, OpenSky fallback).
FR8: If the active Provider becomes unavailable (down, rate-limited, or discontinued), system continues operating against the Local Cache and/or another configured Provider rather than failing outright.
FR9: When an Aircraft's Data Age indicates a stale fix, system projects an estimated current position from last known speed, heading, and timestamp.
FR10: System displays Prediction Confidence (High/Medium/Low) alongside any predicted position (High <60s, Medium 60-180s, Low >180s Data Age).
FR11: User can choose a prediction mode: Off (raw provider position only) or Estimated (linear projection).
FR12: For any selected (or top-ranked) aircraft, system shows a plain-language look direction and Elevation Angle (e.g. "Look Northwest, 38°, Elevation 29°"), computed from observer altitude, aircraft altitude, and distance, accurate to within 5° bearing / 3° elevation.
FR13: User can switch to a Compass View plotting nearby aircraft around a compass rose; tapping an aircraft opens its detail pane (FR3).
FR19: System caches aircraft, airline, and airport metadata locally (SQLite) so repeat lookups don't require re-fetching from a Provider.
FR20: When no Provider is reachable, system continues to serve previously cached aircraft, airport, and airline lookups rather than presenting an empty/broken state.
FR22: User can configure: location/coordinates, Detection Radius, active Provider(s), refresh interval, units (imperial/metric), theme, prediction mode, and display toggles.

**Deferred to v0.2+ (documented for completeness, not built in this breakdown):**

FR14: User can view a camera-free, phone-like directional sky display showing aircraft positioned by bearing and elevation ("AR-style" view).
FR15: User can view nearby aircraft on an OpenStreetMap-based map showing aircraft icons, recent trails, the user's location, and the Prediction Engine's projected path.
FR16: User can search for a specific aircraft by flight number, registration, airline, ICAO hex, or airport.
FR17: User can filter the aircraft list by category (military, helicopters, general aviation, cargo, private) and by minimum/maximum altitude or distance.
FR18: System notifies the user when a nearby aircraft matches a configurable "interesting" list.
FR21: System can source live aircraft data with no internet connection via a local `dump1090` instance fed by a user-owned RTL-SDR receiver.

### NonFunctional Requirements

NFR1: Cold start under 2 seconds.
NFR2: Steady-state memory under 150 MB.
NFR3: CPU under 5% at idle/normal refresh.
NFR4: List refresh interval configurable in the 1-5 second range.
NFR5: Loss of any single Provider must not take down the app (reliability).
NFR6: Local-first by design — no forced cloud account, self-hostable, no telemetry/analytics phone-home by default (privacy).
NFR7: Prediction computation must not visibly delay list refresh (runs within the existing refresh cycle, not as a blocking step).
NFR8: Linux only, Wayland-first (GNOME, KDE Plasma, Hyprland, Sway, COSMIC, River, Niri), no X11-specific dependencies.
NFR9: Native desktop app, not a web app or mobile app.
NFR10: Distributed via Flatpak, AppImage, and native distro packages.

### Additional Requirements

**Starter template (impacts Epic 1 Story 1):** Architecture specifies scaffolding the project from the official [`emilk/eframe_template`](https://github.com/emilk/eframe_template) — the egui/eframe maintainers' own starter, kept in lockstep with egui releases.

**Paradigm & module structure:** Hexagonal (Ports & Adapters). `domain/` (pure: NormalizedAircraft, PredictionEngine, VisibilityScore, zero I/O) · `ports/` (AircraftProvider, LocationSource, Cache traits) · `adapters/providers/` (adsb_exchange.rs, opensky.rs, later dump1090.rs) · `adapters/location/` (geoclue.rs, gpsd.rs, manual.rs) · `adapters/cache/` (sqlite.rs) · `app/` (Aircraft State Manager — sole mutable-state writer) · `ui/` (egui/eframe views) · `config.rs` (typed Config, parsed once).

**Stack (verified current):** Rust 2024 edition · egui/eframe 0.35.x · tokio 1.53.x · reqwest 0.13.x · serde/serde_json 1.x · toml 1.1.x · rusqlite 0.40.x (chosen over sqlx — sync fits a single-user desktop app) · zbus 5.x with a hand-written `#[proxy]` trait talking to Geoclue2 directly (not the abandoned `geoclue-zbus` wrapper crate) · chrono (timestamps) · tracing (local-file logging only, no phone-home).

**Architecture invariants (AD-1 through AD-7) governing implementation:**
- AD-1: `domain/` depends on nothing; `adapters/*` depend on `domain/`+`ports/`, never each other (except a designated shared unit-conversion helper); `ui/` depends only on `app/`.
- AD-2: `app/` is the sole writer of aircraft state, owns all location/provider fallback decisions, and publishes one `DataSourceStatus{Live|Stale|Offline}` value all UI surfaces read from. Ephemeral UI-local state (search text, filter selection) is exempt.
- AD-3: Every data source (commercial API or local SDR) implements `AircraftProvider`; no provider-identity branching outside its own adapter.
- AD-4: `VisibilityScore`/`PredictionEngine` are pure functions; `PredictionEngine::predict` returns a `Prediction` companion type (position, bearing, elevation, ETA, confidence), joined to `NormalizedAircraft` by ICAO Hex in `app/`.
- AD-5: `tokio` owns provider I/O and refresh; `egui`'s render loop never awaits network calls directly.
- AD-6: SQLite reached only via the `Cache` port, latest-snapshot-shaped only (no time-series/track log), with its own `CacheError` distinct from `ProviderError`.
- AD-7: TOML config parsed once into a typed `Config`; Settings changes flow through `app/` as sole writer, which pushes a reload signal to subscribed adapters (not a one-time copy).

**Deployment:** No backend/server, no staging/prod split — single native binary per packaging target (Flatpak, AppImage, native distro packages). No CI/CD architecturally required for this hobby project. No telemetry or crash-reporting service; logs stay local via `tracing`'s file sink.

**Deferred (explicitly out of scope for this build's architecture):** exact Visibility Score weight formula (tunable constants, not user-configurable), Advanced/Future prediction modes, `dump1090` provider implementation, Map/Search/Filters/Notifications module mapping, test framework/coverage strategy (standard `cargo test`, no CI gate), cache schema migration strategy.

### UX Design Requirements

**Design tokens (DESIGN.md):**

UX-DR1: Implement the color token system — dark-mode default (`surface-base` #0B0E12 through `accent-red` #FF4D4D) with a full light-mode pair set (`-light` suffixed), per DESIGN.md's Colors section. No pure white/black anywhere.
UX-DR2: Implement the typography system — `data`/`data-lg` monospace face (Departure Mono with fallback chain) for all flight data, `ui`/`heading` humanist sans (Inter) for labels/chrome, per DESIGN.md's Typography section with specified font sizes (14px/22px/13px/16px).
UX-DR3: Implement spacing/rounding scale — tight list-row-gap (2px), low corner rounding (2-4px, `full` reserved for badges/pills only), no drop shadows anywhere (glow-based depth instead, per DESIGN.md Elevation & Depth).

**Components (DESIGN.md Components + EXPERIENCE.md Component Patterns — each needs both visual spec and behavior):**

UX-DR4: List row component — click selects and opens Aircraft Detail as an overlay/side-panel (list stays visible behind it, not a navigation push); re-sorts live and animates position changes (no instant snap) as Visibility Score changes.
UX-DR5: Confidence badge component — color-coded pill (cyan/amber/red) with `foreground-color` text always paired with the color, never color-alone; appears on any row/detail showing a predicted position.
UX-DR6: Direction callout component — the "Look Northwest, 38°, Elevation 29°" readout in the large data typeface; present on Aircraft Detail and as a persistent top-ranked-aircraft callout on Main List.
UX-DR7: Compass rose component — hairline ring, amber aircraft markers, cyan for the top-ranked/selected marker (kept in sync with Main List's notion of "the one"); click opens Detail, hover shows callsign+distance inline.
UX-DR8: View switcher component — persistent, always-visible control (not a hamburger menu) between Main List and Compass View (with slots reserved for the deferred AR/Map views).
UX-DR9: Settings control component — label + control (toggle/select/numeric input) rows, inline-editable, saved immediately on change (no separate Save step); inline error text in `accent-red` under the offending row on validation failure.

**Information Architecture (EXPERIENCE.md):**

UX-DR10: Four MVP surfaces — Main List (default view), Aircraft Detail (overlay from any surface), Compass View, Settings (persistent header entry point, not journey-gated). Deferred surfaces (AR-style Sky View, Map View, Search & Filters, Notification Toast) get IA placeholders but no implementation this round.

**State Patterns (EXPERIENCE.md — each needs a concrete implementation per surface):**

UX-DR11: Loading (cold start) — skeleton-row placeholders, no spinner/logo splash, on Main List and Compass View.
UX-DR12: Stale/offline-degraded — visible persistent banner + dimmed data (driven by `app/`'s single `DataSourceStatus` value per Architecture AD-2) across Main List, Compass View, and Aircraft Detail simultaneously — never inferred locally per-surface.
UX-DR13: Low-confidence prediction — badge/number stay visible but color-coded confidence drops as Data Age crosses the 60s/180s thresholds.
UX-DR14: Empty state (no aircraft in radius) — factual one-line message + current Detection Radius, on Main List; Compass View inherits the same message rendered as an empty rose.
UX-DR15: Selected aircraft drops from feed (Aircraft Detail open) — pane stays open with last-known data, dimmed per the stale treatment, confidence falls to Low; does not auto-close.

**Voice and Tone:**

UX-DR16: Departures-board register throughout — terse, factual status words (EN ROUTE / LANDING / DEPARTED), no cutesy empty-state copy, units never vague ("about 12 miles").

**Accessibility Floor:**

UX-DR17: Every color-coded state pairs with text/icon, never color alone. Keyboard navigability (arrow keys move list selection) is a floor, not a stretch. Text respects OS-level font-size scaling except fixed-width numeric data displays.

**Key Flows / visual reference:**

UX-DR18: Three HTML key-screen mocks exist (Main List, Aircraft Detail, Compass View at `mockups/` in the UX run folder) as the visual reference for those three surfaces — implementation should match them; the spine text wins on any conflict.

### FR Coverage Map

FR1: Epic 1 - Nearby aircraft list, sorted by Visibility Score
FR2: Epic 1 - Visibility Score computation
FR3: Epic 1 - Aircraft detail pane
FR4: Epic 1 - Location sourcing with fallback chain
FR5: Epic 1 - Configurable detection radius
FR6: Epic 1 - Pluggable provider architecture
FR7: Epic 1 - MVP data provider (ADS-B Exchange); Epic 5 - completes the fallback provider (OpenSky Network)
FR8: Epic 3 - Provider failure resilience
FR9: Epic 3 - Delayed-feed position prediction
FR10: Epic 3 - Prediction confidence display
FR11: Epic 3 - Prediction mode setting
FR12: Epic 2 - Bearing + elevation guidance
FR13: Epic 2 - Compass view
FR14: Deferred (v0.2+) - AR-style directional sky view - not covered in this breakdown
FR15: Deferred (v0.2+) - Interactive map - not covered in this breakdown
FR16: Deferred (v0.2+) - Search - not covered in this breakdown
FR17: Deferred (v0.2+) - List filters - not covered in this breakdown
FR18: Deferred (v0.2+) - Interesting-aircraft alerts - not covered in this breakdown
FR19: Epic 3 - Metadata caching
FR20: Epic 3 - Offline degradation
FR21: Deferred (v0.2+) - Local SDR provider - not covered in this breakdown
FR22: Epic 4 - Settings UI
FR3 (route sub-field): Epic 6 - completes the origin/destination display FR3 always specified but Story 1.3/1.5 could never deliver (no live-position provider carries route data)
FR19 (airline/airport metadata): Epic 6 - completes the airline/airport caching FR19 always specified but Story 3.3 could never deliver (same root cause as above)
FR23 (new, epics.md-only -- not in the original prd.md): Epic 6 - FIDS-style top-5 flight board
FR3 (registration/manufacturer/operator/owner sub-fields, completes): Epic 7 - completes the remaining identity fields FR3 always specified (registration, owner, manufacturer, operator) that no provider's live-position feed has ever carried, the same root cause Epic 6 already fixed for FR3's route sub-field
FR13 (refines): Epic 8 - adds zoom and selective commercial-flight labeling to the Compass View
FR5 (refines): Epic 8 - Detection Radius presets and custom entry become unit-aware (miles under Imperial, not always km)
FR22 (fixes): Epic 8 - Settings' Refresh Interval field silently reverts a committed edit instead of persisting it
FR24 (new, epics.md-only -- not in the original prd.md): Epic 8 - airline branding (logo where available) and a larger, denser layout on the FIDS board

## Epic List

### Epic 1: See What's Overhead
Users can launch FlightScope and get a ranked list of nearby aircraft with full identification detail — the core "I see a plane, what is it?" loop, end to end. Location sourcing, the provider abstraction, and the first working provider all have to exist together before anything is visible, so they're one epic rather than three that would deliver nothing independently. Story 1 scaffolds the project from the `emilk/eframe_template` starter per the architecture spine.
**FRs covered:** FR1, FR2, FR3, FR4, FR5, FR6, FR7

### Epic 2: Find It With Your Eyes
Users get bearing/elevation direction assistance and a compass view — the feature that turns "I know what it is" into "I can actually locate it in the sky."
**FRs covered:** FR12, FR13

### Epic 3: Trust the Data
Users keep getting a usable, honest picture even when the feed is delayed or a provider goes down — trajectory prediction with confidence display, provider failover, and offline-capable local caching, grouped together since they all hinge on the same `app/`-owned data-source-health state (architecture AD-2/AD-6).
**FRs covered:** FR8, FR9, FR10, FR11, FR19, FR20

### Epic 4: Make It Yours
Users can configure location, radius, provider, refresh rate, units, theme, and prediction mode from one settings surface, with changes taking effect immediately.
**FRs covered:** FR22

### Epic 5: A Second Set of Eyes
Users can run FlightScope on OpenSky Network instead of (or as an alternative to) ADS-B Exchange — completing FR7's original "primary + fallback provider" scope that Story 1.3 deferred, and making the Provider selector Story 4.1 added to Settings actually functional (today it's structurally present but inert). OpenSky's free tier is credit-limited (~4000 lookups/day) rather than request-rate-limited like ADS-B Exchange, so the adapter's auth flow, query shape, and default refresh cadence all need to be shaped around that constraint specifically — a distinct concern from Epic 1's original provider work, not a bug fix to it.
**FRs covered:** FR7 (completes)

### Epic 6: The Big Board
Users can see a departures-board-style view of the top 5 nearby aircraft with their actual route (where each one is coming from and headed to) — closing a gap the PRD carried from the very start (FR3's own route field, FR19's "airline and airport metadata" caching) but no live-position provider (ADS-B Exchange, OpenSky) has ever been able to fill, since neither carries route data in their position feeds. A new free route-lookup adapter (adsbdb.com, verified live during this epic's creation) supplies it, cached locally so repeat callsigns don't re-query on every sighting. **Scope boundary, disclosed:** this delivers *route* (origin/destination airports), not literal scheduled departure/arrival clock times — no data source this project uses (or was approved for this pass) carries real schedule times; a commercial flight-schedule API was considered and explicitly declined in favor of the free option.
**FRs covered:** FR3 (route sub-field, completes), FR19 (airline/airport metadata, completes), FR23 (new)

### Epic 7: The Full Manifest
Users get the rest of FR3's promised identity fields — registration, manufacturer, type, and registered owner/operator — for whichever aircraft they actually select, not just the current top 5; the Main List's own placeholder dashes get the same fix wherever that data is already being resolved; and the FIDS tab becomes a proper single-aircraft rotating board instead of a static 5-row list. Reuses Epic 6's `adsbdb.com` adapter and cache pattern for a sibling aircraft-metadata endpoint rather than introducing a second data source.
**FRs covered:** FR3 (registration/manufacturer/operator/owner sub-fields, completes), FR23 (refines: single rotating display, not a static list)

### Epic 8: Polish Pass
A grab-bag of user-reported polish items that don't share a single theme the way Epics 1-7 each did, grouped into one epic purely for sprint-tracking convenience: the FIDS board gets a bigger, denser, airline-branded redesign closer to a real departures-board display; the Main List's row width stops visually shifting per-row; the Compass View gains zoom and selective commercial-flight callsign labels; Detection Radius becomes unit-aware (miles under Imperial) matching Settings' existing Altitude field precedent; and a real Settings bug (Refresh Interval silently reverting a committed edit) gets fixed. Each story stands alone and can ship independently — there is no shared architectural thread forcing them into one epic beyond scheduling.
**FRs covered:** FR13 (refines), FR5 (refines), FR22 (fixes), FR24 (new)

## Epic 1: See What's Overhead

Users can launch FlightScope and get a ranked list of nearby aircraft with full identification detail — the core "I see a plane, what is it?" loop, end to end.

### Story 1.1: Project Scaffold & App Shell

As a developer,
I want a running FlightScope window scaffolded from the standard egui starter with the architecture's module skeleton in place,
So that every subsequent story has a working app shell and consistent structure to build into.

**Acceptance Criteria:**

**Given** a fresh checkout of the repository
**When** the project is built with `cargo run` on a current stable Rust 2024-edition toolchain
**Then** a native window opens showing the FlightScope shell (empty Main List surface) within the NFR1 cold-start budget (<2s)
**And** the project is scaffolded from `emilk/eframe_template` per the architecture spine
**And** the module tree matches the architecture's Structural Seed (`domain/`, `ports/`, `adapters/{providers,location,cache}/`, `app/`, `ui/`, `config.rs`), even where modules are still stubs
**And** the DESIGN.md color/typography/spacing token system (UX-DR1–3) is wired into the base theme, with dark (default) and light variants selectable and no drop shadows anywhere

### Story 1.2: Location Sourcing & Detection Radius

As a user,
I want FlightScope to determine my location automatically (or fall back sensibly) and respect a configured detection radius,
So that the app knows where to look without requiring GPS hardware.

**Acceptance Criteria:**

**Given** no location override is set
**When** the app starts
**Then** it sources location in priority order — user-entered coordinates → Geoclue → GPSD → manual map pin (FR4) — via `adapters/location/*` behind the `LocationSource` port, with `app/` owning the fallback decision (AD-2)
**And** if a higher-priority source is unavailable, it falls back to the next without a restart

**Given** location and a Detection Radius / observer altitude are set in the TOML config (FR5) — the editable Settings UI for this arrives in Epic 4
**When** the app reads config at startup
**Then** the configured radius bounds subsequent aircraft queries (verified in Story 1.4)

### Story 1.3: Fetch Live Aircraft Data From a Provider

As a user,
I want FlightScope to fetch real aircraft data from a data provider,
So that the app has live data to show me.

**Acceptance Criteria:**

**Given** the app is running with a configured location and radius
**When** FlightScope requests aircraft data
**Then** it fetches from ADS-B Exchange via the `AircraftProvider` port (FR6, FR7), normalizing responses into `NormalizedAircraft`
**And** no provider-identity branching exists anywhere outside `adapters/providers/adsb_exchange.rs` (AD-3)
**And** the fetch runs on `tokio` and never blocks `egui`'s render loop (AD-5)
**And** refresh interval defaults within the 1–5s range (NFR4)

### Story 1.4: Nearby Aircraft List Ranked by Visibility Score

As a user,
I want to see aircraft within my detection radius ranked by how likely I am to actually spot them,
So that the most findable aircraft is always at the top.

**Acceptance Criteria:**

**Given** aircraft data is being fetched (1.3) for a configured location/radius (1.2)
**When** the Main List renders
**Then** every aircraft within the Detection Radius appears as a list row (UX-DR4) showing callsign/airline, type, route, altitude, distance, and bearing indicator (FR1)
**And** rows are sorted by Visibility Score — distance, altitude, bearing, heading-toward-observer, brightness estimate, Data Age (FR2) — not raw distance
**And** a farther, higher, unobstructed-heading aircraft ranks above a closer, low, receding one
**And** the list re-sorts live with animated (not instant-snap) position changes as scores shift between refresh cycles
**And** with zero aircraft in radius, the list shows the factual empty-state message plus current Detection Radius (UX-DR14)
**And** Main List is the default view on launch (UX-DR10)

### Story 1.5: Aircraft Detail Pane

As a user,
I want to select any aircraft and see its full identification info,
So that I have everything I need to positively identify it.

**Acceptance Criteria:**

**Given** the Main List is showing aircraft (1.4)
**When** the user selects a row
**Then** an Aircraft Detail overlay/side-panel opens (list stays visible behind it) showing registration, owner, manufacturer, type, operator, origin, destination, distance, bearing, altitude, speed, heading, vertical speed, ETA overhead, Data Age, and photo when available (FR3)
**And** closing the panel returns to the list without losing scroll position

## Epic 2: Find It With Your Eyes

Users get bearing/elevation direction assistance and a compass view — the feature that turns "I know what it is" into "I can actually locate it in the sky."

### Story 2.1: Bearing + Elevation Direction Assistance

As a user,
I want to see exactly where to look (bearing and elevation) for the top-ranked or selected aircraft,
So that I can find it in the sky.

**Acceptance Criteria:**

**Given** an aircraft is selected (or none selected, defaulting to top-ranked) with valid, non-stale position data
**When** Direction Assistance renders
**Then** it shows a plain-language look direction and elevation angle (e.g. "Look Northwest, 38°, Elevation 29°") computed from observer altitude, aircraft altitude, and distance (FR12)
**And** the computed bearing is accurate to within 5° and elevation to within 3° of the true geometric value
**And** it renders in the large data typeface (`data-lg`) per DESIGN.md, both as a persistent top-ranked callout on Main List and inside Aircraft Detail (UX-DR6)

### Story 2.2: Compass View

As a user,
I want a compass view plotting nearby aircraft around a compass rose,
So that I get a spatial rather than numeric read on where things are.

**Acceptance Criteria:**

**Given** aircraft data is available (Epic 1)
**When** the user switches to Compass View via the view switcher (UX-DR8)
**Then** nearby aircraft render as markers on a compass rose (hairline ring, amber markers) positioned by bearing/distance (FR13)
**And** the top-ranked/selected aircraft's marker renders in cyan, staying in sync with Main List's notion of "the one" (UX-DR7)
**And** clicking a marker opens Aircraft Detail; hovering shows callsign + distance inline
**And** with zero aircraft in radius, Compass View shows an empty rose with the same message as Main List's empty state (UX-DR14)

## Epic 3: Trust the Data

Users keep getting a usable, honest picture even when the feed is delayed or a provider goes down — trajectory prediction with confidence display, provider failover, and offline-capable local caching, grouped together since they all hinge on the same `app/`-owned data-source-health state (architecture AD-2/AD-6). Stories are ordered so cache (3.3) lands before the stories that depend on it (3.4, 3.5).

### Story 3.1: Trajectory Prediction for Delayed Feeds

As a user,
I want FlightScope to estimate an aircraft's current position when its feed is delayed,
So that the displayed position/bearing stays accurate between stale updates.

**Acceptance Criteria:**

**Given** an aircraft's Data Age indicates a stale fix and prediction mode is Estimated
**When** the system computes the aircraft's displayed position
**Then** `PredictionEngine::predict` projects an estimated current position from last known speed, heading, and timestamp (FR9), returning a `Prediction` companion type joined to the `NormalizedAircraft` by ICAO Hex in `app/` (AD-4)
**And** Direction Assistance (Epic 2) reflects the predicted position, not the last raw fix, once prediction is enabled
**And** prediction computation never visibly delays list refresh (NFR7)

### Story 3.2: Prediction Confidence & Mode

As a user,
I want to see how much to trust a predicted position, and be able to turn prediction off,
So that I know when the data might be off and can control the tradeoff.

**Acceptance Criteria:**

**Given** a predicted (non-raw) position is being displayed
**When** the Confidence badge renders (UX-DR5)
**Then** it shows High (Data Age <60s) / Medium (60–180s) / Low (>180s) (FR10), color-coded with the color always paired with a text label
**And** confidence visibly drops as staleness crosses each threshold, without ever hiding the underlying number (UX-DR13)

**Given** prediction mode is set in config — Off or Estimated (FR11); the editable Settings toggle arrives in Epic 4
**When** mode is Off
**Then** only raw provider positions are shown, with no predicted/confidence badge state

### Story 3.3: Local Metadata Cache

As a user,
I want aircraft/airline/airport metadata cached locally,
So that repeat lookups don't require re-fetching from a provider.

**Acceptance Criteria:**

**Given** aircraft/airline/airport metadata has been fetched at least once
**When** the same entity is looked up again
**Then** it's served from the local SQLite cache via the `Cache` port (FR19), latest-snapshot-shaped (one row per entity, upsert semantics) per AD-6, without re-fetching from a Provider
**And** cache failures surface as their own `CacheError`, distinct from `ProviderError` (AD-6)

### Story 3.4: Provider Failure Resilience

As a user,
I want FlightScope to keep working when my data provider goes down,
So that a single vendor outage doesn't break the app.

**Acceptance Criteria:**

**Given** the active Provider becomes unavailable (down, rate-limited, or discontinued)
**When** `app/` detects the failure via the shared `ProviderError` shape
**Then** it fails over to the Local Cache (3.3) and/or another configured Provider rather than failing outright (FR8), per `app/`'s sole ownership of fallback decisions (AD-2)
**And** `app/` publishes `DataSourceStatus = Stale` or `Offline`, which Main List, Compass View, and Aircraft Detail all read from the same single value (AD-2) to show a persistent stale/offline banner + dimmed data (UX-DR12) — never inferred locally per-surface
**And** this never reads as the app crashing or blanking (NFR5)

### Story 3.5: Offline Degradation

As a user,
I want FlightScope to keep showing my previously-seen data when I have no network,
So that the app degrades gracefully instead of going blank.

**Acceptance Criteria:**

**Given** no Provider is reachable
**When** the user views Main List, Compass View, or Aircraft Detail
**Then** previously cached aircraft, airport, and airline lookups continue to display (FR20), marked stale via the `DataSourceStatus = Offline` banner (UX-DR12) rather than presented as live

**Given** a selected aircraft in Aircraft Detail subsequently drops out of the live feed
**When** Detail remains open
**Then** it keeps showing last-known data with the stale dimming treatment and confidence falls to Low, rather than auto-closing (UX-DR15)

## Epic 4: Make It Yours

Users can configure location, radius, provider, refresh rate, units, theme, and prediction mode from one settings surface, with changes taking effect immediately.

### Story 4.1: Settings Surface & Live Configuration

As a user,
I want to configure location, radius, provider, refresh interval, units, theme, and prediction mode from one settings surface,
So that I can tune FlightScope to my situation without editing a config file by hand.

**Acceptance Criteria:**

**Given** the app is running
**When** the user opens Settings via the persistent header entry point (UX-DR10, not journey-gated)
**Then** they can view and edit: location/coordinates, Detection Radius, active Provider(s), refresh interval, units (imperial/metric), theme (dark/light), and prediction mode (Off/Estimated) (FR22)
**And** each row uses the settings-control component — label + control, inline-editable (UX-DR9)

**Given** the user changes any setting
**When** the change is confirmed
**Then** it takes effect immediately without restarting the app — the change flows through `app/` as sole writer, which updates the in-memory `Config` and pushes a reload signal to subscribed adapters (AD-7), not a one-time copy
**And** `app/` owns whether/when the change is persisted back to the TOML file

**Given** the user enters an invalid value (e.g. malformed coordinates)
**When** the change is saved
**Then** inline error text appears under the offending settings-control row in `accent-red`; the rest of the form stays editable (UX-DR9)

## Epic 5: A Second Set of Eyes

Users can run FlightScope on OpenSky Network instead of (or as an alternative to) ADS-B Exchange — completing FR7's original "primary + fallback provider" scope that Story 1.3 deferred, and making the Provider selector Story 4.1 added to Settings actually functional. Provider selection stays **manually chosen, one active at a time, effective on next launch** (a disclosed exception to FR22/Story 4.1's "immediate" rule) — true automatic failover between two simultaneously-live providers would require `AircraftProvider` to become dyn-compatible (`Box<dyn AircraftProvider>`), which Story 3.4 already deferred and this epic does not reopen.

### Story 5.1: OpenSky Network Provider Adapter

As a user without an ADS-B Exchange key (or who wants a lower-commitment alternative),
I want FlightScope to fetch live aircraft data from OpenSky Network,
So that I have a working, free data source option.

**Acceptance Criteria:**

**Given** `FLIGHTSCOPE_OPENSKY_API_CLIENT` and `FLIGHTSCOPE_OPENSKY_API_SECRET` are set in the environment
**When** FlightScope requests aircraft data from OpenSky
**Then** it authenticates via OpenSky's OAuth2 client-credentials flow, caching and refreshing the bearer token as needed rather than re-authenticating on every fetch
**And** it queries OpenSky's states endpoint with a bounding box derived from the configured observer coordinates + Detection Radius (OpenSky's API takes a `lamin`/`lomin`/`lamax`/`lomax` bounding box, not a center point + radius — the conversion is this adapter's own responsibility, not `domain/`'s)
**And** normalizes the response into `NormalizedAircraft` via `adapters/providers/opensky.rs`, implementing the `AircraftProvider` port exactly like `adsb_exchange.rs` does, with no provider-identity branching outside this file (AD-3)

**Given** either `FLIGHTSCOPE_OPENSKY_API_CLIENT` or `FLIGHTSCOPE_OPENSKY_API_SECRET` is unset
**When** OpenSky is the active provider
**Then** `fetch` returns `ProviderError::Unavailable` (same precedent `adsb_exchange.rs` sets for a missing key), logged once at construction, not spammed every poll

**Given** OpenSky returns HTTP 429 (daily credit quota exhausted)
**When** the adapter maps the response
**Then** it returns `ProviderError::RateLimited`, matching `adsb_exchange.rs`'s existing status-mapping pattern, so Story 3.4's existing provider-failure cache-fallback handles it with no new `app/` logic needed

### Story 5.2: Functional Provider Selection with Rate-Limit-Safe Defaults

As a user,
I want to actually pick OpenSky or ADS-B Exchange as my active provider from Settings, with a refresh interval that won't blow through OpenSky's daily quota,
So that switching providers is safe and doesn't require editing the config file by hand.

**Acceptance Criteria:**

**Given** the user selects a Provider in Settings (previously structurally present but inert per Story 4.1's disclosed scope boundary)
**When** the change is confirmed
**Then** the config's `provider` field updates and persists (AD-7), taking effect on the **next app launch** — Settings visibly communicates that this one field needs a restart (e.g. inline note under the Provider row), so the "immediate" expectation every other Settings row sets isn't silently broken here

**Given** OpenSky is the active provider (`config.provider == Provider::OpenSky`)
**When** the user edits the refresh interval in Settings, or a fresh/switched-to config needs a default
**Then** the valid range is OpenSky's own safe floor — 600–3600s (10–60 min), distinct from ADS-B Exchange's existing 300–3600s range — enforced by the same validated-numeric-row pattern `numeric_row` already uses, via a distinct per-provider minimum this story adds rather than overloading the existing ADS-B Exchange constant
**And** a config defaulting or switching to OpenSky with a refresh interval below that floor is corrected to OpenSky's own default (900s / 15 min), the same way `Config::sanitized` already recovers an out-of-range value today

**Given** `main.rs` starts polling
**When** it constructs the active provider
**Then** it branches once on `config.provider` (`Provider::AdsbExchange => AdsbExchangeSource::new()`, `Provider::OpenSky => OpenSkySource::new()`) before calling `AircraftStateManager::start_polling`, preserving `start_polling`'s existing single-concrete-`P: AircraftProvider` generic signature — no dynamic dispatch introduced

## Epic 6: The Big Board

Users can see a departures-board-style view of the top 5 nearby aircraft with their actual route (where each one is coming from and headed to). Neither ADS-B Exchange nor OpenSky's live-position feeds carry route data — `NormalizedAircraft.origin`/`destination`/`airline` have been `None` for every aircraft since Story 1.3, by disclosed design, because the PRD always anticipated a separate route/registry lookup enrichment source (FR3's own route field, FR19's "airline and airport metadata" caching) that no story ever built. This epic closes that gap with a new free route-lookup adapter (`adsbdb.com`, verified live against the real API during this epic's creation — `GET https://api.adsbdb.com/v0/callsign/{callsign}`, no auth), locally cached so a repeat callsign sighting doesn't re-query on every poll cycle. **Scope boundary, disclosed:** this delivers *route* (origin/destination airports), not literal scheduled departure/arrival clock times — no data source this project uses carries real schedule times; a commercial flight-schedule API (e.g. FlightAware AeroAPI) was considered and explicitly declined for this pass in favor of the free option.

### Story 6.1: Route Lookup Adapter + Local Route Cache

As a user,
I want FlightScope to know where a nearby aircraft is coming from and going to,
So that its route can be shown on the FIDS display.

**Acceptance Criteria:**

**Given** a valid callsign
**When** FlightScope looks up its route
**Then** it queries `adsbdb.com`'s callsign endpoint (`GET https://api.adsbdb.com/v0/callsign/{callsign}`, no authentication required) via a new `RouteLookup` port + `AdsbdbSource` adapter (`adapters/route/adsbdb.rs`), normalizing the response into a new `ports::Route` type (origin/destination airport name + ICAO + IATA code, airline name) — no provider-identity branching outside this file (AD-3)

**Given** an unrouted or unknown callsign
**When** the lookup returns HTTP 404 (`adsbdb.com`'s documented "unknown callsign" response)
**Then** it returns `RouteLookupError::NotFound`, not a hard failure — a large fraction of real-world callsigns (GA, military, some cargo) genuinely have no route on record; this is a common, expected outcome the caller must handle gracefully, not an error condition

**Given** a callsign whose route was already looked up recently
**When** it's looked up again
**Then** the result is served from a new local SQLite cache (`RouteCache` port, implemented alongside the existing `Cache` port on `SqliteCache` via a new `route_cache` table keyed by callsign) rather than re-querying `adsbdb.com` — routes for a scheduled-airline callsign rarely change flight-to-flight, so a multi-day cache lifetime is appropriate, a deliberately different shape/purpose than the aircraft-position `Cache`'s own latest-snapshot semantics (AD-6), not a repurposing of it

### Story 6.2: FIDS Top-5 Flight Board

As a user,
I want a departures-board-style view of the top 5 nearby aircraft with their routes,
So that I can see at a glance what's overhead and where each one is coming from and going to.

**Acceptance Criteria:**

**Given** aircraft data is available (Epic 1)
**When** the user switches to the new FIDS view via the view switcher (alongside List/Compass)
**Then** the top 5 aircraft by Visibility Score (FR2's existing sole sort key — the same ranking Main List already uses) render as departures-board-style rows

**Given** a displayed aircraft's route hasn't been looked up yet, or its cache entry has expired
**When** `app/` processes a poll cycle
**Then** it looks up (and caches, via Story 6.1) that aircraft's route for exactly the current top-5 set — not the full visible aircraft list — keeping route-lookup traffic proportionate to what's actually displayed, not the entire Detection Radius

**Given** a route lookup is still pending, unavailable, or came back `NotFound`
**When** the FIDS row renders
**Then** it shows the aircraft's already-known fields (callsign, type, distance, bearing) with the route fields as a factual placeholder ("—" / "Route unknown") rather than blocking the row or fabricating a route

**Given** this epic's disclosed scope boundary
**When** the FIDS row renders
**Then** it shows origin/destination airports (from Story 6.1), not literal scheduled departure/arrival clock times — no data source in this project provides real schedule times

## Epic 7: The Full Manifest

Users can select any nearby aircraft — not just one of the current top 5 — and actually see its registration, manufacturer, type, and registered owner/operator, instead of a wall of "—" placeholders. FR3 has specified these fields since the very first epic, but no live-position feed (ADS-B Exchange, OpenSky) has ever carried them: `NormalizedAircraft.manufacturer`/`operator` have been `None` for every aircraft since Story 1.3, by the same disclosed root cause Epic 6 already fixed for FR3's route sub-field. This epic closes the rest of that gap with a sibling lookup against the same free `adsbdb.com` API Epic 6 already depends on (`GET https://api.adsbdb.com/v0/aircraft/{mode_s}`, no authentication, verified live during this epic's creation), locally cached the same way. It also fixes two display bugs this gap left behind — the Main List's identity line permanently showing placeholder dashes for airline/route, and the Detail pane's "Route" field reading a domain field (`aircraft.origin`/`destination`) that Story 1.3 disclosed would always be `None` even though Story 6.1/6.2 built a working route-resolution pipeline that simply was never wired into the Detail pane — and turns the FIDS tab from a static 5-row list into a single rotating "big board" entry. **Scope boundary, disclosed:** `adsbdb.com`'s aircraft record exposes one "registered owner" concept, not separate owner and operator data, so the Detail pane's previously separate, always-empty "Owner" row is merged into a single "Operator / Owner" row rather than fabricating a distinction the data doesn't make — the same "make the call, disclose it" precedent Epic 6 set for its own schedule-time scope boundary. The API also returns an aircraft photo URL when available (`url_photo`); this epic stores it if present but does not render an image, since loading a remote texture into egui is a distinct effort from this epic's text-field scope — left for a future story.

### Story 7.1: Aircraft Metadata Lookup Adapter + Local Metadata Cache

As a user,
I want FlightScope to know a nearby aircraft's registration, manufacturer, type, and registered owner/operator,
So that the Detail pane and other views can show who and what I'm actually looking at, not just its callsign and position.

**Acceptance Criteria:**

**Given** a valid ICAO hex (mode-S) identifier
**When** FlightScope looks up its aircraft metadata
**Then** it queries `adsbdb.com`'s aircraft endpoint (`GET https://api.adsbdb.com/v0/aircraft/{mode_s}`, no authentication required, verified live during this story's creation) via a new `AircraftMetadataLookup` port + adapter, normalizing the response into a new `ports::AircraftMetadata` type (registration, manufacturer, type description, ICAO type designator, registered owner/operator name, optional photo URL) — no provider-identity branching outside this adapter file (AD-3)

**Given** an ICAO hex with no metadata on record
**When** the lookup returns HTTP 404 (`adsbdb.com`'s documented `{"response":"unknown aircraft"}` body — a different, incompatible shape from the success response, same as Story 6.1's callsign endpoint)
**Then** it returns `AircraftMetadataLookupError::NotFound`, not a hard failure — plenty of real-world aircraft (foreign military, unregistered, or simply not in this free registry) genuinely have no record, matching Story 6.1's identical precedent for unrouted callsigns

**Given** an ICAO hex whose metadata was already looked up recently
**When** it's looked up again
**Then** the result is served from a new local SQLite cache (`AircraftMetadataCache` port, implemented alongside `Cache`/`RouteCache` on `SqliteCache` via a new `aircraft_metadata_cache` table keyed by ICAO hex) rather than re-querying `adsbdb.com` — an aircraft's registration/manufacturer/owner changes far less often than its route, so this cache uses a longer TTL (30 days) than Story 6.1's 7-day route cache, a deliberately different lifetime for a deliberately different kind of fact

**Given** the same underlying `adsbdb.com` API this project already depends on (Story 6.1)
**When** this adapter is implemented
**Then** it lives in `adapters/route/adsbdb.rs` as a second trait implementation on the existing `AdsbdbSource` struct (mirroring how `SqliteCache` already implements both `Cache` and `RouteCache` on one struct) rather than a duplicate HTTP client, since it's the same base URL, same client, same host

### Story 7.2: Selection-Aware Metadata & Route Resolution, Wired into the Detail Pane

As a user,
I want the Aircraft Detail pane to actually show registration, manufacturer, type, operator, and route for whichever aircraft I select,
So that tapping any aircraft — not just one of the current top 5 — gives me its real identity, not a wall of "—".

**Acceptance Criteria:**

**Given** Story 6.2's existing route resolution is scoped to only the top `FIDS_TOP_N` aircraft by Visibility Score (AD-4 deviation, disclosed in Epic 6)
**When** the user selects an aircraft in Main List or Compass View that is outside that top-N set
**Then** `app/`'s poll cycle also resolves (and caches) that selected aircraft's route and metadata each cycle — via a new `AircraftStateManager::set_selected_aircraft(&self, icao_hex: Option<String>)` / `selected_aircraft_handle()` pair that `ui/mod.rs` calls whenever selection changes — so the resolution set each cycle is "top `FIDS_TOP_N`, plus the current selection if different," not the full visible list

**Given** a resolved route and/or metadata exists for the selected aircraft
**When** the Aircraft Detail pane (`ui/detail.rs`) renders
**Then** Registration, Manufacturer, and Type prefer the resolved `AircraftMetadata` value over the live-feed's own field only when the live feed didn't supply one (e.g. OpenSky never supplies `registration`/`aircraft_type` at all; ADS-B Exchange sometimes does) — the live feed's own value wins whenever both exist, since it's fresher, with the resolved metadata purely as fallback, never an override

**Given** `adsbdb.com`'s aircraft metadata only exposes a single "registered owner" concept, not separate owner and operator data
**When** the Detail pane renders
**Then** the previously separate, always-hardcoded-"—" "Owner" row is removed and merged into a single "Operator / Owner" row sourced from the resolved metadata's registered-owner field — this epic's disclosed scope boundary, not an oversight

**Given** the Detail pane's "Route" field currently reads `aircraft.origin`/`aircraft.destination`, which are permanently `None` (Story 1.3's disclosed scope boundary — no live feed ever populates them)
**When** the Detail pane renders
**Then** it reads the resolved `Route` instead (from this story's selection-aware resolution, or from `top_routes` if the selected aircraft is already in the top-N set) — the dead read is deleted, not left in place alongside the fix

**Given** no metadata or route has resolved yet for a newly-selected aircraft (still in flight to `adsbdb.com`, or the lookup came back `NotFound`)
**When** the Detail pane renders
**Then** it shows the existing "—" placeholder for whichever fields aren't yet available, exactly as it does today — no spinner or loading state is introduced for this (matches Story 6.2's identical "pending/unavailable" precedent for FIDS route cells)

### Story 7.3: Enrich Main List Rows With Resolved Route and Type Data

As a user,
I want the Main List's identity line to show real airline and route information when it's available, instead of a row of em-dashes,
So that the list itself is useful at a glance, not just the Detail pane.

**Acceptance Criteria:**

**Given** an aircraft row in `ui/main_list.rs` currently renders its identity line as `"{airline} · {aircraft_type} · {route}"`, where `airline` and `route` are unconditionally `"—"` today (Story 1.3's scope boundary — `airline`/`origin`/`destination` were always `None`)
**When** that aircraft is one Story 7.2's selection-aware resolution (or Story 6.2's top-N FIDS resolution) has already resolved a route for this poll cycle
**Then** the identity line shows the real airline name and `format_route(...)` output for that aircraft instead of the placeholder dashes

**Given** an aircraft row whose `aircraft_type` field is empty on the live feed (OpenSky never supplies it)
**When** resolved `AircraftMetadata` (Story 7.1) is available for that aircraft
**Then** the row falls back to the metadata's ICAO type designator for the type portion of the identity line, the same fallback-not-override precedent Story 7.2 establishes for the Detail pane

**Given** this story does not expand route/metadata resolution beyond what Stories 6.2/7.2 already resolve each cycle (top `FIDS_TOP_N` plus the current selection)
**When** an aircraft further down the Main List has no resolved data
**Then** its identity line keeps showing "—" for the unresolved portions exactly as today — this story is a display-layer fix for data that's already being fetched, not a new resolution-scope expansion (that would reintroduce the unproportionate-traffic problem Epic 6's AD-4 deviation specifically avoided)

### Story 7.4: FIDS Rotating Single-Aircraft Board

As a user,
I want the FIDS tab to show one aircraft at a time, cycling through the top 5, instead of a static list,
So that it reads like an actual departures board — one flight's full details at a glance, not a cramped 5-row table.

**Acceptance Criteria:**

**Given** the user is on the FIDS tab
**When** it renders
**Then** it shows exactly one aircraft's full board entry (callsign, hardware/type, manufacturer where resolved, distance, bearing, and route) at a time — no list of the other 4 rendered below or alongside it, replacing Story 6.2's static 5-row layout entirely

**Given** more than one aircraft is in the current top-`FIDS_TOP_N` set
**When** roughly `FIDS_ROTATION_INTERVAL` (6 seconds) elapses since the last switch
**Then** the displayed entry advances to the next aircraft in the ranked top-N list, wrapping back to the first after the last — rotation state (current index, last-switched timestamp) lives in `FlightScopeApp` (`ui/mod.rs`) as ephemeral UI-local state, not `app/`, since it's purely a presentation concern (the same "ui-local, not app-owned" precedent `main_list.rs`'s own `the_one_icao_hex` selection state already sets)

**Given** the top-N set's membership or order changes between rotations (an aircraft entered/left detection range, or the ranking reshuffled)
**When** the rotation timer next fires or the view re-renders
**Then** the current index clamps into the new list's bounds rather than panicking or showing a stale/out-of-range entry

**Given** exactly one aircraft (or zero) is in the top-N set
**When** the FIDS tab renders
**Then** rotation is a no-op (one aircraft: it just stays displayed; zero: the existing empty state renders, unchanged from Story 6.2)

**Given** egui is an immediate-mode UI with no built-in timer/animation ticking
**When** the FIDS tab is the active view
**Then** the render call requests a repaint scheduled for the remaining time until the next rotation (`ctx.request_repaint_after`), so the display advances on its own without requiring user input to trigger a redraw — scoped to only while the FIDS tab is active, not a global always-on repaint timer for the whole app

## Epic 8: Polish Pass

A grab-bag of user-reported polish items grouped into one epic purely for sprint-tracking convenience — each story below stands alone and can ship independently.

### Story 8.1: FIDS Board Visual Redesign with Airline Branding

As a user,
I want the FIDS board to look and feel like an actual departures-board display — bigger, denser, with the airline's own branding — instead of a plain text panel,
So that the single-entry board Story 7.4 introduced actually reads as a "big board," not a slightly larger version of the old cramped row.

**Acceptance Criteria:**

**Given** `adsbdb.com`'s existing flight-route response (already consumed by `AdsbdbSource`/`RouteLookup`, Story 6.1) includes the airline's `icao`/`iata` codes alongside its `name` in the same `airline` object the app already parses
**When** `RawAirline`/`ports::Route` are extended to also capture `airline_iata`/`airline_icao`
**Then** the board has a stable per-airline code to key artwork off of, with no new upstream endpoint required for the code itself

**Given** an airline code is available for the currently-displayed board entry
**When** a free, unauthenticated logo image source is selected and verified live during this story's creation (a specific CDN/URL is not yet chosen or confirmed working — this story's own first task is to find and verify one, the same "verify live during story creation" discipline Epics 6/7 already established for their own data sources)
**Then** the board renders that airline's logo image next to its identity text; when no logo is available for the airline (unknown code, lookup miss, or the fetch fails), the board falls back to text-only exactly as it renders today — a missing logo is never a blocking or broken state

**Given** Story 7.4's rewrite already established the single-rotating-entry layout (callsign, type + manufacturer, distance + bearing, route) as this view's baseline
**When** this story reworks that layout
**Then** the board occupies more of the available panel space (materially larger than Story 7.4's own sizing, closer to filling the FIDS tab's central panel), with a denser information layout that fits the new logo alongside the existing fields — the existing fields are not removed, only re-laid-out and given more room

**Given** logo images are fetched over the network and egui textures must be loaded/registered explicitly (unlike text, which needs no such step)
**When** a logo is being fetched or fails to load
**Then** the board never blocks or panics waiting on it — the existing text fields render immediately regardless of logo-fetch state, with the logo appearing once (and if) it successfully loads, matching this project's own established "resolve asynchronously, degrade gracefully" precedent for route/metadata resolution (Stories 6.2/7.2)

**Given** fetched logo images benefit from the same "don't refetch on every cycle" reasoning already applied to route/metadata (Stories 6.1/7.1)
**When** a logo has already been fetched for a given airline code
**Then** it's cached (in-memory is sufficient — unlike route/metadata, a logo image is deterministic per airline code with no TTL-relevant staleness, so no SQLite persistence is required for this story's scope) rather than re-fetched every time that airline appears

### Story 8.2: Consistent Main List Row Width

As a user,
I want every row in the Main List to be the same width, not shift depending on what's in it,
So that the list looks like a stable table, not a jittery pile of differently-sized cards.

**Acceptance Criteria:**

**Given** `main_list.rs`'s `render_row`/`render_top_ranked_callout` currently wrap each row in an `egui::Frame` with no explicit width, so each row's rendered width is whatever its own content naturally requires (callsign length, identity-line text length, whether a confidence badge is present)
**When** the Main List renders more than one row
**Then** every row's frame renders at the same width — either the full available width of the list's containing panel, or the width of the single widest row this frame (naturally-narrower rows pad out to match), whichever this story's implementation determines is the better fit for the existing `components.settings-control`-adjacent row styling already established

**Given** the list is inside a resizable window
**When** the window is resized
**Then** row width tracks the change (matching "constant to the width of the window" when that's the chosen basis) rather than staying pinned to whatever width was computed at an earlier size

**Given** this is a display-only sizing fix
**When** implemented
**Then** no row's existing content, fields, click handling, or dimming behavior changes — only the frame's width computation

### Story 8.3: Compass View Zoom and Selective Commercial Flight Labels

As a user,
I want to zoom the Compass View and see callsigns on some of the commercial aircraft around me, not have to guess which marker is which,
So that the compass rose is actually useful for identifying a specific aircraft, not just its general direction.

**Acceptance Criteria:**

**Given** `compass.rs` currently maps every aircraft's marker position linearly from `distance_km` against the full configured `detection_radius_km` (no existing zoom/scale concept)
**When** the user interacts with a new zoom control (scroll-to-zoom and/or +/- buttons — this story's own first task is picking the control, no existing DESIGN.md token specifies one)
**Then** the effective distance-to-rose-radius mapping changes independently of `detection_radius_km` itself (zooming in shows a closer subset of the detection radius in more spatial detail; zooming back out returns to the full radius), with a sensible minimum/maximum zoom bound so markers can't be zoomed into an unreadable single point or back out past the full configured radius

**Given** the rose currently renders every in-range aircraft as an unlabeled colored marker (Story 2.2)
**When** an aircraft is a commercial flight (has a resolved callsign matching typical airline callsign shape, or a resolved `Route`/`AircraftMetadata` already available from Stories 6.2/7.2/7.3's existing resolution) and is among a bounded number of labeled markers per frame (a small cap, e.g. the same handful the FIDS board already surfaces — this story's own task to pick the exact number and selection rule)
**Then** its callsign renders as a small label next to its marker

**Given** labeling every single marker would recreate the exact clutter this story exists to avoid ("not so many it gets" — illegible)
**When** more eligible commercial aircraft are in range than the label cap
**Then** only the capped subset (e.g. by Visibility Score, the app's existing sole ranking metric) gets a label; the rest render as today's unlabeled markers, not an error or missing state

**Given** zoom state is a presentation concern local to this one view
**When** implemented
**Then** it lives as ephemeral UI-local state in `FlightScopeApp` (the same AD-2 "expanded panels"/ephemeral-state exemption `current_view`/`fids_rotation_index` already use), not `app/`, and resets to the default (fully-zoomed-out) view when the user switches away from Compass and back — no persistence requirement stated or implied

### Story 8.4: Unit-Aware Detection Radius

As a user,
I want Detection Radius presets and custom entry to show in miles when I'm using Imperial units, not always in kilometers,
So that the radius control matches every other unit-aware field in Settings (Altitude, Distance, Speed) instead of being the one field that doesn't.

**Acceptance Criteria:**

**Given** `config::RADIUS_PRESETS_KM` is a single fixed `[5.0, 10.0, 25.0, 50.0, 100.0, 200.0]` km ladder always labeled `"{preset:.0} km"` regardless of `Units`, and FR5 itself only ever specified presets illustratively ("e.g. 5/10/25/50/100/200 km")
**When** `Units::Imperial` is active
**Then** the Settings radius-preset row shows a separate, mile-native preset ladder (this story's own task to pick round mile values, e.g. 2/5/10/20/50/100 mi per the reported request, rather than a direct unrounded km→mi conversion of the existing ladder) labeled in miles, each preset still committing the correct underlying `detection_radius_km` value (converted via the existing `domain::km_to_mi`/its inverse)

**Given** `Units::Metric` is active
**When** the same row renders
**Then** it shows exactly today's existing km preset ladder and labels, unchanged

**Given** the "Custom radius (km)" numeric row currently always displays/accepts kilometers regardless of `Units`, unlike the Altitude row (which already converts via `Units::Imperial => domain::ft_to_m(altitude_display)` / `Units::Metric => altitude_display`)
**When** `Units::Imperial` is active
**Then** the custom radius row's label and displayed/edited value switch to miles, converting to/from the underlying `detection_radius_km` storage value the same way Altitude already converts to/from meters — the same pattern, not a new one

**Given** a user switches `Units` while a custom radius is already set
**When** the switch happens
**Then** the underlying `detection_radius_km` value is unchanged (no silent radius change from a units toggle) — only its displayed/edited representation switches, exactly as Altitude's existing unit-switch behavior already establishes

### Story 8.5: Fix Settings Refresh Interval Silently Reverting

As a user,
I want a Refresh Interval value I type and commit to actually stick,
So that Settings' one broken numeric field doesn't quietly discard my change the moment I click elsewhere.

**Acceptance Criteria:**

**Given** the reported symptom is a typed, in-range Refresh Interval value visually reverting to its prior value immediately after clicking away, with no error message shown
**When** this story begins
**Then** its first task is establishing a reliable interactive repro against the real running binary (not just the existing `#[ignore]`d/unit-test surface) — a prior investigation this session built a real synthetic multi-frame click/type/blur regression test (`egui::Context::run_ui` across hover/press/release/type/blur frames, the same technique `ui/mod.rs`'s existing `simulate_tab_click` already established) and found that the *identical* technique against the Altitude field (not reported broken) exhibits the same "does not commit on a synthetic click-elsewhere blur" behavior — meaning that specific synthetic-input technique cannot, by itself, distinguish a real refresh-interval-specific bug from a test-harness artifact, and interactive verification against the live binary is required before concluding what the actual defect is

**Given** a real, reproducible defect is confirmed (interactively or via a corrected test technique)
**When** it's fixed
**Then** a regression test exists that would have failed before the fix and passes after — reusing/adapting the multi-frame synthetic-input approach above if it can be made to reliably distinguish working (Altitude/Radius) from broken (Refresh Interval) behavior, since both currently share the exact same `numeric_row` code path

**Given** `validate_refresh_interval`'s enforced range (300-3600s for ADS-B Exchange, 600-3600s for OpenSky, both existing rate-limit-safety floors from Story 5.2) is stricter than Altitude's or Radius's own validation
**When** investigating
**Then** rule out (and disclose either way in this story's own Dev Notes/Completion Notes) whether the reported symptom is actually this range silently rejecting an out-of-range value the user didn't notice the small red error text for, as a distinct possibility from a true commit-path bug — these would call for different fixes (clearer inline range hinting vs. a wiring fix) and this story should not guess which without checking

**Given** whichever the root cause turns out to be
**When** fixed
**Then** the fix does not regress Altitude's, Radius's, or any other `numeric_row`-based field's existing working commit behavior — full suite green, same as every other story in this project
