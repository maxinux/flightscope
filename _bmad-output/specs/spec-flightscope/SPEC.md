---
id: SPEC-flightscope
companions:
  - "{project-root}/_bmad-output/planning-artifacts/prds/prd-FlightScope-2026-07-21/prd.md"
  - "{project-root}/_bmad-output/planning-artifacts/prds/prd-FlightScope-2026-07-21/addendum.md"
  - "{project-root}/_bmad-output/planning-artifacts/ux-designs/ux-FlightScope-2026-07-21/DESIGN.md"
  - "{project-root}/_bmad-output/planning-artifacts/ux-designs/ux-FlightScope-2026-07-21/EXPERIENCE.md"
  - "{project-root}/_bmad-output/planning-artifacts/architecture/architecture-FlightScope-2026-07-21/ARCHITECTURE-SPINE.md"
sources: []
---

> **Canonical contract.** This SPEC and the files in `companions:` are the complete, preservation-validated contract for what to build, test, and validate. Source documents listed in frontmatter are for traceability only — consult them only if you need narrative rationale or prose color this contract intentionally omits.

# SPEC — FlightScope

## Why

A vision to realize: Billy wants a fast, honest answer to "I see a plane. What is it?" — without digging through a flight-tracker website built for dispatchers, and without depending on any single commercial data vendor that could vanish or start charging. FlightScope is a personal, for-fun project he intends to publish on GitHub with no growth expectations, but it should still work well enough that he actually uses it and isn't embarrassed to point someone at the repo.

## Capabilities

- **CAP-1 — Aircraft Discovery & Identification**
  - **intent:** Show aircraft within the user's detection radius, ranked by likelihood of being visually spottable (not raw distance), with a detail view giving full identification.
  - **success:** The top-ranked entry is demonstrably more visible than lower-ranked entries per the scoring inputs (distance, altitude, bearing, heading-toward-observer, brightness estimate, data freshness); selecting any entry shows registration, type, operator, route, altitude, speed, heading, vertical speed, ETA overhead, and data age.

- **CAP-2 — Location & Detection Radius**
  - **intent:** Determine observer location via a prioritized fallback (user-entered coordinates → Geoclue → GPSD → manual map pin), and let the user set a detection radius and observer altitude.
  - **success:** With no GPS hardware and no manual entry, the app still functions via the Geoclue/GPSD/manual-pin fallback without a restart; changing the radius immediately changes which aircraft are shown.

- **CAP-3 — Multi-Provider Data & Resilience**
  - **intent:** Source aircraft data through a swappable provider abstraction (commercial APIs or a local SDR feed) so no single vendor is a point of failure.
  - **success:** The app keeps operating (serving cached data) when the active provider becomes unreachable; adding or switching a provider requires no UI changes.

- **CAP-4 — Trajectory Prediction**
  - **intent:** Estimate an aircraft's current position when its feed is delayed, using its last known speed, heading, and timestamp, with a displayed confidence level.
  - **success:** A stale-fix aircraft's displayed position updates via prediction rather than freezing on the last raw fix; displayed confidence visibly drops as staleness crosses defined thresholds.

- **CAP-5 — Spotting / Direction Assistance**
  - **intent:** Tell the user exactly where to look — bearing and elevation angle — for any aircraft, both as a plain-language callout and on a compass view.
  - **success:** For a given aircraft position and observer altitude, the app produces a bearing/elevation reading within the architecture-defined accuracy tolerance, viewable both as text and plotted on the compass rose.

- **CAP-6 — Local Cache & Offline Support**
  - **intent:** Cache aircraft, airline, and airport metadata locally so repeat lookups don't require the network, and degrade visibly — never silently — when offline.
  - **success:** With no network reachable, previously-seen aircraft, airport, and airline data still displays, clearly marked stale rather than presented as live.

- **CAP-7 — Settings & Configuration**
  - **intent:** Let the user configure location, detection radius, active provider(s), refresh interval, units, theme, and prediction mode from a single settings surface.
  - **success:** Changing any setting takes effect without restarting the app.

## Constraints

- Linux desktop only, Wayland-first (GNOME, KDE Plasma, Hyprland, Sway, COSMIC, River, Niri) — no X11-specific dependencies. Rules out cross-platform web/Electron-style approaches.
- Local-first and privacy-respecting by design: no forced cloud account, no telemetry/analytics phone-home by default. Rules out analytics SDKs and cloud crash-reporting services.
- Performance budget: cold start under 2s, steady-state memory under 150MB, CPU under 5% at idle/normal refresh, refresh interval configurable 1–5s. Rules out heavy runtimes/frameworks.
- Native Rust + egui/eframe desktop binary, hexagonal/ports-and-adapters paradigm (per the architecture spine). Rules out web-view-based or non-Rust implementations.
- No FAA-grade positional accuracy required — this is an approximation tool. Bends how much precision/verification engineering any capability warrants.

## Non-goals

Permanent — not what FlightScope is trying to be, at any version:

- Air traffic control or anything resembling operational ATC guidance.
- Flight planning.
- A full aircraft-tracking history service (long-term historical analytics/archival).
- A full FlightRadar24 replacement.

Deferred — real product ideas, explicitly not in this build (v0.2+ candidates):

- Interactive map view, in-app search and filters, "interesting aircraft" notifications.
- AR-style camera-free directional sky view.
- Local SDR (`dump1090`) provider for fully offline operation.
- "Advanced" (turn-aware) and "Future" (wind-correction) prediction modes.

## Success signal

Billy uses FlightScope when he hears or sees a plane overhead and it correctly identifies the aircraft often enough that he trusts it over reaching for a phone app; the project is still in active use — not abandoned — a month after the v0.1 release.

## Assumptions

- Capabilities are scoped at the MVP (v0.1) feature-area level, one-to-one with the architecture spine's own Capability → Architecture Map, rather than at the PRD's 22-item FR level — that granularity stays in the adopted `prd.md` companion rather than being re-derived into the kernel or a new companion.
- All five upstream documents (PRD, addendum, DESIGN.md, EXPERIENCE.md, ARCHITECTURE-SPINE.md) are treated as adopted companions rather than absorbed-and-discarded sources, since each still carries downstream-relevant detail (FR-level acceptance criteria, data-model fields and math, visual tokens, behavioral patterns, and build invariants respectively) that the lean kernel deliberately does not restate.
