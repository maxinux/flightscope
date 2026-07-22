---
title: FlightScope
status: draft
created: 2026-07-21
updated: 2026-07-21
---

# PRD: FlightScope
*Working title — confirm.*

## 0. Document Purpose

This PRD defines FlightScope, a native Linux/Wayland desktop application for identifying aircraft visible overhead. It's written for the builder (Billy, working solo on a for-fun open-source project) and for downstream workflows — UX, architecture, and epic/story breakdown — that will build on it. Terms are Glossary-anchored (§3), features are grouped with globally-numbered Functional Requirements nested under them (§4), and every place this document guessed rather than confirmed is tagged inline `[ASSUMPTION]` and indexed in §9. Deep technical material the user already proposed — tech stack, architecture diagram, provider trait design, config schema, prediction math — lives in `addendum.md` alongside this PRD rather than duplicated here; architecture work should start there.

## 1. Vision

FlightScope answers one question, fast: *"I see a plane. What is it?"* You're outside, a plane crosses overhead, and within seconds you know its airline, type, route, and how to find it again with your eyes — no digging through a cluttered flight-tracker website built for dispatchers.

It's a native Wayland desktop app for Linux (GNOME, KDE, Hyprland, Sway, COSMIC, and friends), built local-first and provider-agnostic: it doesn't lock in to one commercial ADS-B API, keeps working if a provider disappears or throttles, and can eventually run entirely offline against a local SDR receiver. It's not trying to replace FlightRadar24 or serve air traffic control — it's a glanceable, personal spotting tool for people who look up.

## 2. Target User

### 2.1 Jobs To Be Done

- **Aviation enthusiasts** — "what's that airplane?" satisfied in seconds, without digging.
- **Families** — a kid hears a plane and wants to know where it's going; a parent gets an instant, understandable answer.
- **Photographers** — identify an aircraft *before* the shot, to frame/caption it correctly.
- **Spotters** — want registration, route, altitude, airline, and aircraft type at a glance — the details a casual tool usually hides.
- **Travelers / curious people** — idle curiosity while sitting outside.

### 2.2 Non-Users (v1)

Not built for air traffic controllers, professional dispatchers, or anyone needing FAA-grade positional accuracy or a full historical tracking/analytics service — see Non-Goals (§5).

### 2.3 Key User Journeys

*Hobby-scoped — single-sentence form per persona rather than full flow narratives.*

- **UJ-1. A spotter identifies a plane crossing overhead.** A spotter hears/sees an aircraft, opens FlightScope, and within seconds sees it at the top of the visibility-sorted list with type, airline, and a bearing/elevation cue telling them exactly where to look.
- **UJ-2. A kid asks "where's that plane going?" and gets an answer.** A parent glances at the FlightScope list, reads the route (origin → destination) off the top entry, and answers the kid before the plane is out of sight.
- **UJ-3. A photographer frames the shot before the plane arrives.** A photographer checks FlightScope, sees an inbound aircraft's type, distance, and predicted bearing, and pre-frames the shot using the direction-assistance view.

*"Aviation enthusiasts" and "Travelers / curious people" (§2.1) aren't given separate journeys — both are satisfied by the same core loop UJ-1 already covers (open app, get identification fast); they don't drive any distinct feature or scope decision.*

## 3. Glossary

- **Aircraft** — a single tracked flight, normalized from provider data into the Normalized Aircraft Model regardless of source.
- **Provider** — an external or local data source implementing the provider interface (e.g. ADS-B Exchange, OpenSky, FlightAware AeroAPI, a local `dump1090` feed). Full interface design in `addendum.md`.
- **Normalized Aircraft Model** — the provider-agnostic Aircraft record FlightScope operates on internally, regardless of which Provider supplied it.
- **Detection Radius** — the user-configured distance from the observer's location within which aircraft are shown.
- **Visibility Score** — the ranking value used to sort the aircraft list; combines distance, altitude, bearing, heading-toward-observer, a brightness estimate, and data freshness. Not the same as raw distance.
- **Data Age** — elapsed time since a given Aircraft record was last updated by its Provider.
- **Prediction Engine** — the subsystem that estimates an Aircraft's current position when its Data Age indicates a delayed feed.
- **Prediction Confidence** — High / Medium / Low rating shown alongside a predicted position; degrades as Data Age grows.
- **Elevation Angle** — the vertical look-angle from the observer to the Aircraft, derived from observer altitude, Aircraft altitude, and distance; paired with bearing for Direction Assistance.
- **Direction Assistance** — the bearing + Elevation Angle guidance ("Look Northwest, 38°, Elevation 29°") that tells the user where to physically look.
- **Compass View** — a screen plotting nearby Aircraft around a compass rose centered on the observer.
- **Local Cache** — the on-disk SQLite store of aircraft/airline/airport metadata used to avoid repeat downloads and to support degraded offline operation.

## 4. Features

### 4.1 Aircraft Discovery & Identification
**Description:** The core loop: FlightScope continuously shows aircraft within the user's Detection Radius, ranked by Visibility Score, so the one most likely to actually be visible in the sky sits at the top. Selecting an entry opens a detail pane with everything a spotter would want to know. Realizes UJ-1, UJ-2, UJ-3.

#### FR-1: Nearby aircraft list
User can view all aircraft currently within their configured Detection Radius, sorted by Visibility Score (not raw distance). Realizes UJ-1.

**Consequences (testable):**
- List re-sorts as Visibility Score changes between refresh cycles.
- Each row shows at minimum: callsign/airline, aircraft type, route (origin → destination when known), altitude, distance, and bearing indicator.

#### FR-2: Visibility Score ranking
System computes a Visibility Score per aircraft from distance, altitude, bearing, heading-toward-observer, a brightness estimate, and Data Age, and uses it as the sole sort key for FR-1.

**Consequences (testable):**
- A higher, more distant, unobstructed-heading aircraft ranks above a closer but low/receding one (e.g. 20,000 ft / 12 mi outranks 900 ft / behind terrain, per the worked example in discovery).

**Out of Scope:** Actual line-of-sight/terrain occlusion modeling — the "brightness estimate" and heading factors approximate this; true terrain masking is not attempted in v1. `[ASSUMPTION: exact scoring weights are tunable constants set by the developer, not user-configurable in v1. The concrete weighting formula is deliberately deferred to architecture/implementation — see addendum.md — as an implementation decision, not a product decision left unspecified by oversight.]`

#### FR-3: Aircraft detail pane
User can select any aircraft to see registration, owner, manufacturer, aircraft type, operator, origin, destination, distance, bearing, altitude, speed, heading, vertical speed, ETA overhead, Data Age, and (optionally, when available) a photo. Realizes UJ-1, UJ-3.

### 4.2 Location & Detection Radius
**Description:** FlightScope needs to know where the user is and how far out to look. Location sourcing has a clear fallback order so the app works even without GPS hardware.

#### FR-4: Location sourcing
System determines observer location using, in priority order: (1) user-entered coordinates, (2) Geoclue, (3) GPSD, (4) manual pin on a map.

**Consequences (testable):**
- If a higher-priority source is unavailable, system falls back to the next without requiring a restart.

#### FR-5: Configurable detection radius
User can set Detection Radius (e.g. 5/10/25/50/100/200 km presets or a custom value) and observer altitude.

### 4.3 Multi-Provider Data & Resilience
**Description:** No single commercial API should be a single point of failure. Providers are pluggable; the app degrades gracefully rather than breaking when one is unavailable. Full trait design and provider comparison in `addendum.md`.

#### FR-6: Pluggable provider architecture
System fetches aircraft data through a provider abstraction such that adding, removing, or switching a data Provider requires no UI changes.

**Consequences (testable):**
- A new Provider can be added by implementing the provider interface alone, with no changes to ranking, prediction, or display code.

#### FR-7: MVP data provider
System ships with at least one working Provider at v0.1. `[ASSUMPTION: ADS-B Exchange is the primary v0.1 provider, with OpenSky as the fallback/second option, per the user's stated preference "depending on API availability". Confirmed.]`

#### FR-8: Provider failure resilience
If the active Provider becomes unavailable (down, rate-limited, or discontinued), system continues operating against the Local Cache and/or another configured Provider rather than failing outright.

**Consequences (testable):**
- Loss of the primary Provider degrades the UI to "stale/cached data" state rather than crashing or blanking the list.

### 4.4 Trajectory Prediction
**Description:** ADS-B feeds are frequently delayed; FlightScope estimates current position from the last known state so the list and Direction Assistance stay accurate between updates. Full math in `addendum.md`.

#### FR-9: Delayed-feed position prediction
When an Aircraft's Data Age indicates a stale fix, system projects an estimated current position from last known speed, heading, and timestamp.

**Consequences (testable):**
- Displayed bearing/elevation for a stale-fix Aircraft reflects the predicted position, not the last raw fix, once prediction is enabled.

#### FR-10: Prediction confidence display
System displays Prediction Confidence (High/Medium/Low) alongside any predicted position.

**Consequences (testable):**
- High: Data Age under 60 seconds. Medium: Data Age 60–180 seconds. Low: Data Age over 180 seconds. `[ASSUMPTION: the 180-second Medium/Low boundary is newly proposed, not stated by the user — pending confirmation, see OQ-1.]`

#### FR-11: Prediction mode setting
User can choose a prediction mode: **Off** (raw provider position only) or **Estimated** (linear projection). `[ASSUMPTION: "Advanced" turn-aware prediction and "Future" wind-correction modes, both mentioned in discovery, are deferred past MVP — see §6.2 — since the MVP scope explicitly describes only heading/groundspeed-based prediction.]`

**Feature-specific NFRs:**
- Prediction computation must not visibly delay list refresh (runs within the existing refresh cycle, not as a blocking step).

### 4.5 Spotting / Direction Assistance
**Description:** The feature that actually lets someone find the plane with their eyes, not just read about it.

#### FR-12: Bearing + elevation guidance
For any selected (or top-ranked) aircraft, system shows a plain-language look direction and Elevation Angle (e.g. "Look Northwest, 38°, Elevation 29°"), computed from observer altitude, aircraft altitude, and distance. Realizes UJ-1, UJ-3.

**Consequences (testable):**
- Computed bearing is accurate to within 5° and Elevation Angle to within 3° of the true geometric value, given valid, non-stale position data from the active Provider. `[ASSUMPTION: tolerance bounds newly proposed, not stated by the user — pending confirmation, see OQ-1.]`

#### FR-13: Compass view
User can switch to a Compass View plotting nearby aircraft around a compass rose; tapping an aircraft opens its detail pane (FR-3).

#### FR-14: AR-style directional sky view
`[ASSUMPTION: deferred to v0.2+ — a stretch feature, not MVP.]` User can view a camera-free, phone-like directional sky display showing aircraft positioned by bearing and elevation, intended for outdoor/laptop use.

### 4.6 Map View
`[ASSUMPTION: this entire feature is v0.2+ stretch, per the user's explicit Stretch Goals list.]`

#### FR-15: Interactive map
User can view nearby aircraft on an OpenStreetMap-based map showing aircraft icons, recent trails, the user's location, and the Prediction Engine's projected path.

### 4.7 Search & Filters
`[ASSUMPTION: v0.2+ — confirmed with user; not part of MVP.]`

#### FR-16: Search
User can search for a specific aircraft by flight number, registration, airline, ICAO hex, or airport.

#### FR-17: List filters
User can filter the aircraft list by category (military, helicopters, general aviation, cargo, private) and by minimum/maximum altitude or distance.

### 4.8 Notifications
`[ASSUMPTION: v0.2+ — confirmed with user; not part of MVP.]`

#### FR-18: Interesting-aircraft alerts
System notifies the user when a nearby aircraft matches a configurable "interesting" list (examples given in discovery: 747, A380, historical Concorde, military, NASA, Antonov, Beluga, Dreamlifter).

### 4.9 Local Cache & Offline Support
**Description:** A local SQLite cache backs both performance (avoid re-downloading static metadata) and graceful offline degradation.

#### FR-19: Metadata caching
System caches aircraft, airline, and airport metadata locally (SQLite) so repeat lookups don't require re-fetching from a Provider.

#### FR-20: Offline degradation
When no Provider is reachable, system continues to serve previously cached aircraft, airport, and airline lookups and cached map tiles (once Map View exists) rather than presenting an empty/broken state.

**Out of Scope:** Live aircraft data with zero internet connectivity — that requires the local SDR path (FR-21, stretch), not the cache alone.

#### FR-21: Local SDR provider (stretch)
`[ASSUMPTION: v0.2+ per the user's explicit Stretch Goals list.]` System can source live aircraft data with no internet connection via a local `dump1090` instance fed by a user-owned RTL-SDR receiver, implemented as just another Provider (FR-6).

### 4.10 Settings & Configuration
**Description:** All the knobs from the features above surface in one settings UI; no manual config-file editing required for normal use (though the underlying format is human-editable TOML — schema in `addendum.md`).

#### FR-22: Settings UI
User can configure: location/coordinates, Detection Radius, active Provider(s), refresh interval, units (imperial/metric), theme, prediction mode (FR-11), and display toggles (map/compass/trails) once those features exist.

## 5. Non-Goals (Explicit)

- Air traffic control, or anything resembling operational ATC guidance.
- Flight planning.
- A full aircraft-tracking *history* service (long-term historical analytics/archival).
- Being a full FlightRadar24 replacement — FlightScope is a personal spotting tool, not a comprehensive tracking platform.
- FAA-grade positional accuracy — Prediction Confidence (FR-10) exists precisely because this is an approximation tool, not a certified one.

## 6. Platform & Compatibility

- **Linux only, v1.** No Windows/macOS target planned; `[ASSUMPTION: revisit only if there's actual demand later — not a committed roadmap item.]`
- **Wayland-first**, targeting GNOME, KDE Plasma, Hyprland, Sway, COSMIC, River, and Niri, with no X11-specific dependencies.
- **Native desktop app**, not a web app or mobile app.
- Distributed via Flatpak, AppImage, and native distro packages (packaging detail in `addendum.md`).

## 7. Cross-Cutting NFRs

- **Performance:** cold start under 2 seconds; steady-state memory under 150 MB; CPU under 5% at idle/normal refresh; list refresh interval configurable in the 1–5 second range.
- **Reliability:** loss of any single Provider must not take down the app — see FR-8.
- **Privacy:** local-first by design — no forced cloud account, self-hostable, no telemetry/analytics phone-home by default. `[ASSUMPTION: no-telemetry stance confirmed with user, consistent with the stated "privacy friendly" goal.]`

## 8. MVP Scope

### 8.1 In Scope
- Native Wayland desktop application (FR-1–FR-5, FR-9–FR-13, FR-19–FR-20, FR-22)
- Manual or automatic (Geoclue) location, configurable Detection Radius
- At least one working data Provider (FR-7)
- Normalized aircraft model with pluggable provider interface (FR-6)
- Aircraft list sorted by Visibility Score (FR-1, FR-2)
- Detail pane (FR-3)
- Compass/radar view with bearing + elevation (FR-12, FR-13)
- Trajectory prediction, Off/Estimated modes only (FR-9–FR-11)
- Settings UI: provider, refresh interval, units, prediction mode (FR-22)
- SQLite cache for aircraft/airline/airport metadata (FR-19)

### 8.2 Out of Scope for MVP
- Interactive OpenStreetMap view (FR-15) — deferred to v0.2+.
- Local SDR / `dump1090` integration (FR-21) — deferred to v0.2+; flagged by the user as a "huge feature," `[NOTE FOR PM: revisit early in v0.2 planning if timeline allows — this is the feature that removes the internet dependency entirely.]`
- AR-style directional sky view (FR-14) — deferred to v0.2+.
- Aircraft photo integration, satellite/ISS tracking, live ATC audio, Home Assistant/MQTT integration, OLED display mode, multi-monitor dashboard, plugin architecture for extra providers/overlays — all deferred, see `addendum.md` Future Features list.
- Advanced (turn-aware) and Future (wind-correction) prediction modes (§4.4) — deferred.
- Search (FR-16), Filters (FR-17), and Notifications (FR-18) — deferred to v0.2+.

## 9. Success Metrics

Kept intentionally lightweight — this is a personal project shipped to GitHub with no growth expectations. Success is: Billy actually uses it when a plane goes overhead, it correctly identifies aircraft often enough to trust, and it doesn't get abandoned after v0.1.

## 10. Open Questions

1. **OQ-1:** FR-12's proposed bearing/elevation tolerance (±5° bearing, ±3° elevation) and FR-10's proposed Medium/Low confidence boundary (180s) were added during the reviewer pass — they weren't specified in discovery. Reasonable defaults, but worth a sanity check before architecture treats them as hard acceptance bounds.

## 11. Assumptions Index

- §4.1 FR-2 — Visibility Score weights are developer-set constants, not user-configurable in v1; the concrete formula is deliberately deferred to architecture, not omitted by oversight.
- §4.3 FR-7 — ADS-B Exchange is the primary v0.1 Provider, OpenSky the fallback. *(confirmed)*
- §4.4 FR-10 — Prediction Confidence Medium/Low boundary at 180s Data Age. *(pending — OQ-1)*
- §4.4 FR-11 — Only Off/Estimated prediction modes are MVP; Advanced/Future are deferred.
- §4.5 FR-12 — Bearing/elevation tolerance of ±5°/±3°. *(pending — OQ-1)*
- §4.5 FR-14 — AR-style directional view is v0.2+, not MVP.
- §4.6 — Map View (FR-15) is entirely v0.2+, per explicit Stretch Goals.
- §4.7, §4.8 — Search/Filters/Notifications deferred to v0.2+. *(confirmed)*
- §4.9 FR-21 — Local SDR provider is v0.2+.
- §6 — Linux-only is a v1 decision, not a permanent exclusion of other platforms.
- §7 — No telemetry/analytics by default. *(confirmed)*
