---
stepsCompleted: [1, 2, 3, 4, 5, 6]
step1ConfirmedByUser: true
documentsAssessed:
  prd: "{project-root}/_bmad-output/planning-artifacts/prds/prd-FlightScope-2026-07-21/prd.md"
  architecture: "{project-root}/_bmad-output/planning-artifacts/architecture/architecture-FlightScope-2026-07-21/ARCHITECTURE-SPINE.md"
  epics: "{project-root}/_bmad-output/planning-artifacts/epics.md"
  ux:
    - "{project-root}/_bmad-output/planning-artifacts/ux-designs/ux-FlightScope-2026-07-21/DESIGN.md"
    - "{project-root}/_bmad-output/planning-artifacts/ux-designs/ux-FlightScope-2026-07-21/EXPERIENCE.md"
---

# Implementation Readiness Assessment Report

**Date:** 2026-07-21
**Project:** FlightScope

## Document Inventory

### PRD
**Whole:** `prds/prd-FlightScope-2026-07-21/prd.md` (18,707 bytes, modified 2026-07-21)

### Architecture
**Whole:** `architecture/architecture-FlightScope-2026-07-21/ARCHITECTURE-SPINE.md` (15,823 bytes, modified 2026-07-21)

### Epics & Stories
**Whole:** `epics.md` (27,626 bytes, modified 2026-07-21)

### UX Design
**Whole (spine pair):** `ux-designs/ux-FlightScope-2026-07-21/DESIGN.md` (9,051 bytes) + `EXPERIENCE.md` (13,688 bytes), both modified 2026-07-21

## Issues Found

None. No sharded/duplicate versions of any document exist, no required document is missing.

## PRD Analysis

### Functional Requirements

FR1: User can view all aircraft currently within their configured Detection Radius, sorted by Visibility Score (not raw distance). Consequences: list re-sorts as Visibility Score changes between refresh cycles; each row shows at minimum callsign/airline, aircraft type, route (origin → destination when known), altitude, distance, and bearing indicator.
FR2: System computes a Visibility Score per aircraft from distance, altitude, bearing, heading-toward-observer, a brightness estimate, and Data Age, and uses it as the sole sort key for FR1. Consequence: a higher, more distant, unobstructed-heading aircraft ranks above a closer but low/receding one. Out of scope: line-of-sight/terrain occlusion modeling. Exact scoring weights are developer-set constants (deferred to architecture), not user-configurable in v1.
FR3: User can select any aircraft to see registration, owner, manufacturer, aircraft type, operator, origin, destination, distance, bearing, altitude, speed, heading, vertical speed, ETA overhead, Data Age, and (optionally, when available) a photo.
FR4: System determines observer location using, in priority order: (1) user-entered coordinates, (2) Geoclue, (3) GPSD, (4) manual pin on a map. Consequence: if a higher-priority source is unavailable, system falls back to the next without requiring a restart.
FR5: User can set Detection Radius (e.g. 5/10/25/50/100/200 km presets or a custom value) and observer altitude.
FR6: System fetches aircraft data through a provider abstraction such that adding, removing, or switching a data Provider requires no UI changes. Consequence: a new Provider can be added by implementing the provider interface alone, with no changes to ranking, prediction, or display code.
FR7: System ships with at least one working Provider at v0.1 (ADS-B Exchange primary, OpenSky fallback, confirmed).
FR8: If the active Provider becomes unavailable (down, rate-limited, or discontinued), system continues operating against the Local Cache and/or another configured Provider rather than failing outright. Consequence: loss of the primary Provider degrades the UI to a "stale/cached data" state rather than crashing or blanking the list.
FR9: When an Aircraft's Data Age indicates a stale fix, system projects an estimated current position from last known speed, heading, and timestamp. Consequence: displayed bearing/elevation for a stale-fix aircraft reflects the predicted position, not the last raw fix, once prediction is enabled.
FR10: System displays Prediction Confidence (High/Medium/Low) alongside any predicted position. High: Data Age <60s. Medium: 60-180s. Low: >180s (confirmed).
FR11: User can choose a prediction mode: Off (raw provider position only) or Estimated (linear projection). "Advanced" (turn-aware) and "Future" (wind-correction) modes are deferred past MVP. Feature-specific NFR: prediction computation must not visibly delay list refresh.
FR12: For any selected (or top-ranked) aircraft, system shows a plain-language look direction and Elevation Angle (e.g. "Look Northwest, 38°, Elevation 29°"), computed from observer altitude, aircraft altitude, and distance. Consequence: computed bearing accurate to within 5° and Elevation Angle to within 3° of true geometric value, given valid non-stale position data (confirmed).
FR13: User can switch to a Compass View plotting nearby aircraft around a compass rose; tapping an aircraft opens its detail pane (FR3).
FR14 (deferred v0.2+): User can view a camera-free, phone-like directional sky display showing aircraft positioned by bearing and elevation ("AR-style" view).
FR15 (deferred v0.2+): User can view nearby aircraft on an OpenStreetMap-based map showing aircraft icons, recent trails, the user's location, and the Prediction Engine's projected path.
FR16 (deferred v0.2+): User can search for a specific aircraft by flight number, registration, airline, ICAO hex, or airport.
FR17 (deferred v0.2+): User can filter the aircraft list by category (military, helicopters, general aviation, cargo, private) and by minimum/maximum altitude or distance.
FR18 (deferred v0.2+): System notifies the user when a nearby aircraft matches a configurable "interesting" list.
FR19: System caches aircraft, airline, and airport metadata locally (SQLite) so repeat lookups don't require re-fetching from a Provider.
FR20: When no Provider is reachable, system continues to serve previously cached aircraft, airport, and airline lookups (and cached map tiles once Map View exists) rather than presenting an empty/broken state. Out of scope: live aircraft data with zero internet connectivity (requires FR21).
FR21 (deferred v0.2+): System can source live aircraft data with no internet connection via a local `dump1090` instance fed by a user-owned RTL-SDR receiver, implemented as just another Provider.
FR22: User can configure: location/coordinates, Detection Radius, active Provider(s), refresh interval, units (imperial/metric), theme, prediction mode, and display toggles (map/compass/trails) once those features exist.

Total FRs: 22 (16 MVP: FR1-13, FR19, FR20, FR22 — 6 deferred to v0.2+: FR14-18, FR21)

### Non-Functional Requirements

NFR1: Performance — cold start under 2 seconds.
NFR2: Performance — steady-state memory under 150 MB.
NFR3: Performance — CPU under 5% at idle/normal refresh.
NFR4: Performance — list refresh interval configurable in the 1-5 second range.
NFR5: Reliability — loss of any single Provider must not take down the app (see FR8).
NFR6: Privacy — local-first by design: no forced cloud account, self-hostable, no telemetry/analytics phone-home by default (confirmed).
NFR7: Performance — prediction computation must not visibly delay list refresh (runs within the existing refresh cycle, not as a blocking step) (FR11 feature-specific NFR).
NFR8: Platform — Linux only, Wayland-first (GNOME, KDE Plasma, Hyprland, Sway, COSMIC, River, Niri), no X11-specific dependencies.
NFR9: Platform — native desktop app, not a web app or mobile app.
NFR10: Distribution — via Flatpak, AppImage, and native distro packages.

Total NFRs: 10

### Additional Requirements

- Non-Goals (explicit scope boundary, not FR/NFR but binding): air traffic control, flight planning, a full aircraft-tracking history service, being a full FlightRadar24 replacement, FAA-grade positional accuracy.
- MVP scope is explicit in PRD §8: In Scope = FR1-5, FR6-8, FR9-13, FR19-20, FR22. Out of Scope for MVP = FR14-18, FR21, plus Advanced/Future prediction modes and various Future Features (photo integration, satellite/ISS tracking, live ATC audio, Home Assistant/MQTT, OLED mode, multi-monitor dashboard) documented in addendum.md, not FR-numbered.
- Success Metrics (PRD §9) are intentionally lightweight (hobby project, no growth expectations): usage frequency, identification trust, non-abandonment after v0.1 — not independently testable via story ACs, but relevant context for the readiness assessment.
- All 22 FRs have stable IDs cross-referenced throughout PRD, UX, and Architecture documents (verified during earlier reviewer passes on each document).

### PRD Completeness Assessment

The PRD is complete and internally consistent: every FR has a clear requirement statement, most have testable consequences, all `[ASSUMPTION]` tags are resolved and indexed (§11), Open Questions (§10) is empty, and status is `final`. NFRs are concrete and measurable (specific numeric budgets, not vague "should be fast" language). Non-Goals are explicit. This PRD underwent its own reviewer-gate pass (rubric walker) during authoring, which is reflected in its current polish (e.g., merged deferred-feature sections, consistent cross-references).

## Epic Coverage Validation

### Coverage Matrix

| FR | PRD Requirement (summary) | Epic Coverage | Status |
|---|---|---|---|
| FR1 | Nearby aircraft list, sorted by Visibility Score | Epic 1, Story 1.4 | ✓ Covered |
| FR2 | Visibility Score computation | Epic 1, Story 1.4 | ✓ Covered |
| FR3 | Aircraft detail pane | Epic 1, Story 1.5 | ✓ Covered |
| FR4 | Location sourcing with fallback chain | Epic 1, Story 1.2 | ✓ Covered |
| FR5 | Configurable detection radius | Epic 1, Story 1.2 | ✓ Covered |
| FR6 | Pluggable provider architecture | Epic 1, Story 1.3 | ✓ Covered |
| FR7 | MVP data provider (ADS-B Exchange) | Epic 1, Story 1.3 | ✓ Covered |
| FR8 | Provider failure resilience | Epic 3, Story 3.4 | ✓ Covered |
| FR9 | Delayed-feed position prediction | Epic 3, Story 3.1 | ✓ Covered |
| FR10 | Prediction confidence display | Epic 3, Story 3.2 | ✓ Covered |
| FR11 | Prediction mode setting | Epic 3, Story 3.2 | ✓ Covered |
| FR12 | Bearing + elevation guidance | Epic 2, Story 2.1 | ✓ Covered |
| FR13 | Compass view | Epic 2, Story 2.2 | ✓ Covered |
| FR14 | AR-style directional sky view | — | ⚪ Deferred v0.2+ (documented, not a gap) |
| FR15 | Interactive map | — | ⚪ Deferred v0.2+ (documented, not a gap) |
| FR16 | Search | — | ⚪ Deferred v0.2+ (documented, not a gap) |
| FR17 | List filters | — | ⚪ Deferred v0.2+ (documented, not a gap) |
| FR18 | Interesting-aircraft alerts | — | ⚪ Deferred v0.2+ (documented, not a gap) |
| FR19 | Metadata caching | Epic 3, Story 3.3 | ✓ Covered |
| FR20 | Offline degradation | Epic 3, Story 3.5 | ✓ Covered |
| FR21 | Local SDR provider | — | ⚪ Deferred v0.2+ (documented, not a gap) |
| FR22 | Settings UI | Epic 4, Story 4.1 | ✓ Covered |

No FRs appear in epics.md that aren't traceable back to the PRD.

### Missing Requirements

None. All 16 MVP-scope FRs (per PRD §8.1) are covered by a specific epic and story. The 6 v0.2+ FRs (FR14–18, FR21) are explicitly absent from epics.md's FR Coverage Map with a "Deferred (v0.2+) - not covered in this breakdown" annotation on each — this is documented intent carried consistently from the PRD's own MVP Scope section, not an oversight, and was confirmed with the user during epic design.

### Coverage Statistics

- Total PRD FRs: 22
- MVP-scope FRs (PRD §8.1): 16
- FRs covered in epics: 16 / 16 MVP-scope FRs (100%)
- Deferred FRs (intentionally out of this breakdown): 6 / 6, all documented
- Overall FR traceability: 22 / 22 (100%) — every FR is either covered by a story or explicitly and correctly marked deferred

## UX Alignment Assessment

### UX Document Status

Found — `DESIGN.md` + `EXPERIENCE.md` spine pair (bmad-ux), status `final`.

### Alignment Issues

None found.

**UX ↔ PRD:** EXPERIENCE.md's Key Flows (UJ-1, UJ-2, UJ-3) use protagonist titles that mirror PRD §2.3 verbatim, and every IA surface, Component Pattern, and State Pattern in EXPERIENCE.md cites the specific PRD FR it realizes (spot-checked: FR-1, FR-2, FR-3, FR-8, FR-10, FR-12, FR-13, FR-18, FR-20, FR-22 all resolve correctly). No UX requirement exists that isn't traceable to a PRD FR or a PRD-consistent extrapolation (e.g. the empty-state/loading treatments follow directly from PRD's stated NFRs).

**UX ↔ Architecture:** Architecture explicitly supports the two UX requirements that most needed structural backing:
- EXPERIENCE.md's requirement that Main List, Compass View, and Aircraft Detail show a *consistent, single-source* offline/stale banner is directly implemented by Architecture AD-2's `DataSourceStatus{Live|Stale|Offline}` value, published once by `app/` and read by all three surfaces.
- EXPERIENCE.md's Settings pattern ("saved immediately on change, no separate Save step") is directly implemented by Architecture AD-7's config-mutation rule (change flows through `app/`, which pushes a reload signal to adapters rather than requiring a restart).
- EXPERIENCE.md's Foundation section assumes egui/eframe as the UI toolkit (tagged `[ASSUMPTION]` in that document); Architecture's Stack table confirms and pins this as the actual decision (egui/eframe 0.35.x), resolving the assumption.

No UI component described in DESIGN.md/EXPERIENCE.md lacks architectural support, and no architectural decision contradicts a UX requirement.

### Warnings

None.

## Epic Quality Review

Reviewed against create-epics-and-stories best practices, treating every prior claim as unverified until re-checked here.

### Epic Structure Validation

**User value focus:** All 4 epic titles are user-centric outcomes, not technical layers (See What's Overhead / Find It With Your Eyes / Trust the Data / Make It Yours). No "Database Setup"/"API Development"-style technical epic found.

**Epic independence:** Verified by tracing what each epic actually needs:
- Epic 1 stands alone (no dependency on 2/3/4).
- Epic 2 needs only Epic 1's output (aircraft data pipeline).
- Epic 3 needs only Epic 1's output — does not require Epic 2.
- Epic 4 needs surfaces from Epics 1–3 to have something to configure — this is the framework's own sanctioned pattern for a later epic ("uses all previous"), not a violation, since nothing in 1–3 requires Epic 4 to function.

No epic requires a *later* epic. ✅ Compliant.

### Story Quality Assessment

**Story sizing:** All 13 stories deliver a distinct, meaningfully-scoped user or developer outcome; none is an unscoped catch-all ("build the whole X system").

**Starter template compliance:** Architecture specifies `emilk/eframe_template`. Epic 1 Story 1.1 is exactly "Project Scaffold & App Shell," covering scaffolding, the module skeleton, and initial theming. ✅ Compliant with the special check in this step's §5A.

**Database/entity creation timing:** SQLite table creation is scoped to Story 3.3 (Local Metadata Cache) — nothing is created upfront in Story 1.1. ✅ Compliant.

**Forward-dependency sweep (adversarial):** Re-walked every story's Given/When/Then for anything requiring a not-yet-built future story:

🟠 **Major:** Story 1.2's AC — *"Then the configured radius bounds subsequent aircraft queries (verified in Story 1.4)"* — asserts a claim that isn't actually testable until Story 1.4's list/query logic exists. Story 1.2's own deliverable (location resolution + radius/altitude parsed into config) is self-contained and testable in isolation, but this specific AC line oversteps into territory only 1.4 can verify. **Recommendation:** narrow 1.2's AC to what 1.2 itself delivers (e.g. "Then the configured radius and altitude are available in the app's config state") and drop the forward verification claim — Story 1.4's existing AC ("Given...a configured location/radius (1.2)") already covers the actual end-to-end check.

🟡 **Minor:** Stories 1.2 and 3.2 both include a parenthetical "the editable Settings UI/toggle arrives in Epic 4" note. This is scoping language, not a functional dependency (both stories' actual ACs are self-contained via config-file-level behavior), but the phrasing could be misread as "this story isn't done until Epic 4." **Recommendation:** reword to something unambiguous, e.g. "(config-file-only in this story; UI editing lands in Epic 4)."

🟡 **Minor:** Story 1.3 (Fetch Live Aircraft Data) doesn't define fetch-failure behavior itself — that's correctly owned by Epic 3 Story 3.4 (Provider Failure Resilience), so this isn't a defect, but a reader could wonder what 1.3 does on a failed fetch. A one-line cross-reference in 1.3 (e.g. "failure handling: see Epic 3, Story 3.4") would close the ambiguity without changing scope.

**Acceptance criteria quality:** Given/When/Then format used consistently across all 13 stories. Specificity is generally strong — numeric thresholds (5°/3° bearing tolerance, 60s/180s confidence bands, <2s/<150MB/<5% performance budget), named fields, and named components appear throughout rather than vague language ("works correctly"). Error/edge cases are present where the epic owns them (Story 4.1's invalid-input case, Story 3.5's feed-drop case) and correctly absent where a later epic owns them (see the two Minor findings above).

### Special Implementation Checks

**Greenfield indicators:** Initial project setup ✅ (Story 1.1). Development environment configuration ✅ (Story 1.1's `cargo run` on the pinned toolchain). Early CI/CD pipeline — **not present**, but this is a deliberate, documented Architecture decision ("no CI/CD pipeline is architecturally required for a hobby project," ARCHITECTURE-SPINE.md Deployment & Environments), not an oversight — noted here as an intentional, reasoned deviation from the generic checklist item, not a defect.

### Best Practices Compliance Checklist

| Check | Result |
|---|---|
| Epics deliver user value | ✅ |
| Epics function independently (no epic needs a later one) | ✅ |
| Stories appropriately sized | ✅ |
| No forward dependencies (hard blockers) | ✅ (one AC oversteps its own story's verifiable scope — see Major finding, not a hard blocker) |
| Database tables created only when needed | ✅ |
| Clear, testable acceptance criteria | ✅ |
| Traceability to FRs maintained | ✅ (100%, see Epic Coverage Validation above) |

### Findings Summary

- 🔴 Critical: 0
- 🟠 Major: 1 (Story 1.2 AC oversteps its own verifiable scope — recommend narrowing before dev starts on 1.2)
- 🟡 Minor: 2 (ambiguous "arrives in Epic 4" phrasing in 1.2/3.2; missing failure-handling cross-reference in 1.3)

## Summary and Recommendations

### Overall Readiness Status

**READY** — with one recommended fix before Story 1.2 is implemented.

FR traceability is 100% (16/16 MVP FRs covered, 6/6 deferred FRs correctly and explicitly documented as out of scope). Document inventory is clean — no duplicates, nothing missing. UX and Architecture are aligned with each other and with the PRD, including the two places that most needed structural backing (the cross-surface offline banner and live Settings mutation). No critical violations were found in epic or story structure: every epic delivers real user value, no epic requires a later epic to function, no story has a hard forward dependency, and the starter-template and entity-creation-timing checks both pass.

### Critical Issues Requiring Immediate Action

None.

### Recommended Next Steps

1. **Before implementing Story 1.2:** narrow its AC to drop the "(verified in Story 1.4)" claim about bounding aircraft queries — that's only actually testable once 1.4 exists. Scope 1.2's AC to what 1.2 itself delivers (location resolved via fallback chain; radius/altitude correctly parsed into config state). This is a wording fix, not a rescoping — no story boundaries need to move.
2. **Optional polish:** reword the "arrives in Epic 4" notes in Stories 1.2 and 3.2 to make explicit that they're scoping notes, not dependencies (e.g. "config-file-only in this story; UI editing lands in Epic 4").
3. **Optional polish:** add a one-line cross-reference in Story 1.3 pointing to Epic 3 Story 3.4 for fetch-failure handling, so a reader doesn't wonder whether 1.3 silently ignores failures.
4. **Proceed to `bmad-sprint-planning`** — nothing here blocks starting implementation; recommendation 1 is small enough to fix in the same sitting as Story 1.2's actual implementation if you'd rather not touch `epics.md` again right now.

### Final Note

This assessment identified 3 issues (0 critical, 1 major, 2 minor) across epic/story quality — no issues were found in document inventory, FR coverage, or UX/Architecture alignment. None of the 3 findings block moving to implementation; the major finding is a same-sitting wording fix scoped to a single story's AC. Address it before or during Story 1.2, or proceed as-is and catch it in that story's own review.
