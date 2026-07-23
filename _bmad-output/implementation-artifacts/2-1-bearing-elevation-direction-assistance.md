---
baseline_commit: 13c0a9769f1958b8dc5bff9baecfdd4a1fbd3f53
---

# Story 2.1: Bearing + Elevation Direction Assistance

Status: in-progress

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a user,
I want to see exactly where to look (bearing and elevation) for the top-ranked or selected aircraft,
so that I can find it in the sky.

## Acceptance Criteria

1. Given an aircraft is selected (Aircraft Detail is open) or none is selected (Main List shows the top-ranked aircraft's guidance), when Direction Assistance renders, then it shows a plain-language look direction and elevation angle (e.g. "Look Northwest, 38°, Elevation 29°") computed from observer altitude, aircraft altitude, and distance (FR-12).
2. The computed bearing is accurate to within 5° and elevation to within 3° of the true geometric value, given valid, non-stale position data. Both formulas are exact trigonometric ones (not small-angle approximations), so this is trivially satisfied by correct implementation — still worth a direct unit test against known geometry.
3. Renders in `typography.data-lg` per DESIGN.md's `components.direction-callout` token, both as a persistent top-ranked callout on Main List and inside Aircraft Detail (EXPERIENCE.md Component Patterns).
4. **Explicit scope boundary:** no Confidence badge is built, even though both mockups (`key-main-list.html`, `key-aircraft-detail.html`) show one ("HIGH CONFIDENCE") next to the callout — that's FR-10/Story 3.2's job, following the same precedent Story 1.4 and 1.5 each set for deferring mockup elements that belong to a later story.
5. **Explicit scope boundary:** no Compass View integration — plotting aircraft on a compass rose is Story 2.2 (FR-13). This story only builds the numeric/plain-language guidance, reused later by Compass View's hover/detail behavior.
6. **Explicit design decision (not a silent gap):** observer altitude defaults to `0.0` m (sea level/ground) when `Config.observer_altitude_m`/`Location.altitude_m` is `None` — consistent with that field's own established `None` default (Story 1.2). Elevation angle is still computed, just measured from sea level rather than the observer's true (unconfigured) altitude.
7. **Explicit design decision:** "persistent" (EXPERIENCE.md's word for the Main List callout) is interpreted as *"always rendered without requiring a click"* (in contrast to Aircraft Detail, which requires selecting a row) — **not** "pinned above the scrolling list." Nothing in DESIGN.md, EXPERIENCE.md, or the mockups specifies sticky/pinned scroll behavior; the mockup is a static page with no scroll region at all. The callout renders inside the Main List's existing scrollable content, at the top, above the per-row list.
8. **Explicit addition beyond the strict AC text:** the Main List callout includes a one-line aircraft identity subline (callsign · type · route), matching both mockups' `fs-callout-sub`/panel-header content. Without it, "the top-ranked aircraft" is ambiguous — the user has no way to correlate the callout with a specific row. This reuses the exact `"—"`-fallback formatting `render_row` and `domain::format_route` already established; it's not a new component or new scope, just enough identity to make the callout unambiguous.

## Tasks / Subtasks

- [x] Task 1: Add `elevation_deg` and `compass_direction_name` to `src/domain/mod.rs` (AC: #1, #2, #6)
  - [x] **No elevation formula exists anywhere in planning docs** — only prose ("Elevation angle derived from aircraft altitude, distance, and observer altitude," addendum.md "Altitude-to-Elevation computation"). This task originates the concrete function, the same way Story 1.4 originated Visibility Score and Story 1.5 originated the ETA formula.
  - [x] Add `pub fn elevation_deg(observer_altitude_m: Option<f64>, aircraft_altitude_ft: Option<f64>, distance_km: f64) -> Option<f64>`:
    - `None` if `aircraft_altitude_ft` is `None` — can't compute a vertical angle without it.
    - `observer_altitude_m.unwrap_or(0.0)` (AC #6 — sea-level default, matching `Config.observer_altitude_m`'s own default).
    - Convert aircraft altitude feet → meters (`* 0.3048`, same conversion factor style as `eta_overhead_minutes`'s knots→km/h `* 1.852`).
    - `vertical_diff_m = aircraft_altitude_m - observer_altitude_m`; `horizontal_distance_m = distance_km * 1000.0`.
    - `Some(vertical_diff_m.atan2(horizontal_distance_m).to_degrees())` — this is the *exact* elevation-angle formula (not an approximation), and `atan2` safely handles `horizontal_distance_m == 0.0` (directly overhead) without a special-case guard, returning ±90°.
    - **Do not clamp the result.** A negative elevation (aircraft below the observer's own altitude — e.g. an elevated observer, or a low-altitude aircraft near an airfield) is physically valid; don't invent a floor that isn't needed.
  - [x] Add `pub fn compass_direction_name(bearing_deg: f64) -> &'static str` — full-word 8-point compass name ("Northwest", not the existing `compass_abbreviation`'s "NW"), same `rem_euclid(360.0)` / index-into-array pattern as `compass_abbreviation`. **Do not modify or remove `compass_abbreviation`** — Main List rows and Aircraft Detail's existing Bearing field still use it; this is a new sibling function, not a replacement.
  - [x] **Thoroughly unit-testable:** aircraft above observer altitude (positive elevation, check against a hand-computed `atan2` value), aircraft below observer altitude (negative elevation), same altitude (elevation ≈ 0°), directly overhead (`distance_km` = 0.0, elevation = ±90°, no panic), missing aircraft altitude (`None`), missing observer altitude defaults to sea level (compare against explicit `Some(0.0)`), and all 8 `compass_direction_name` points (mirroring the existing `compass_abbreviation_maps_all_eight_points` test).

- [x] Task 2: Build the shared `ui/direction_callout.rs` component (AC: #3, #4)
  - [x] New file — not named in the architecture's Structural Seed (which only lists `main_list.rs`/`detail.rs`/`compass.rs`/`settings.rs`), justified because Main List and Aircraft Detail both need *identical* rendering (AC #3) and this codebase's own most recent code review (Story 1.5) established the "extract a shared helper instead of duplicating" precedent for exactly this kind of cross-surface reuse (`domain::format_route`).
  - [x] `pub fn render(ui: &mut egui::Ui, dark_mode: bool, bearing_deg: f64, elevation_deg: Option<f64>, label: &str, identity_line: Option<&str>)`:
    - Frame using DESIGN.md's already-defined `components.direction-callout` token: `theme::colors::SURFACE_OVERLAY`(`_LIGHT`) background, `theme::colors::BORDER_HAIRLINE` 1px border, `theme::rounding::MD` corners, padding via `theme::spacing::GUTTER`.
    - Label line (`label` param) in `typography.ui`, uppercase-tracked, `ink_secondary` — e.g. "Direction Assistance · Top Ranked" or "Direction Assistance".
    - Main line: `"Look {compass_direction_name(bearing_deg)}"` in `typography.ui` bold-ish/`ink_primary` (matches DESIGN.md's declared `components.direction-callout` — no separate "main" font token exists beyond the component's own `number-font`, so the look-direction line uses the same UI font family as every other non-numeric label in this app, per the established "don't invent a component DESIGN.md doesn't define" discipline from Story 1.5's Detail panel).
    - Numbers line: `"{bearing:.0}°"` + small "BRG" unit label, then `"{elevation}° "` + small "ELEV" unit label (or `"—"` when `elevation_deg` is `None`) — both numbers in `theme::font_id_data_lg()`, colored with the accent-amber token, per `components.direction-callout.number-font`. **Use DESIGN.md's declared `typography.data-lg` (22px), not the mockups' ad hoc 34px (Main List) / 28px (Detail) sizes** — the mockups' own numbers don't even agree with each other, and per this project's established rule (every prior story), the spine wins over a mock's illustrative styling.
    - **`theme::Palette` currently has no amber field** (`surface_base/raised/overlay`, `ink_primary/secondary/disabled`, `border_hairline` only — verified by reading `theme.rs` directly, don't assume). Add an `accent_amber: Color32` field to `Palette` and wire it in `Palette::for_theme` from the existing (currently unused, clippy-flagged-dead) `colors::ACCENT_AMBER`/`colors::ACCENT_AMBER_LIGHT` constants — this is this story's first actual consumer of those constants, and follows the exact pattern every other themed color already uses (a raw constant pair wrapped into one dark/light-aware `Palette` field), not a one-off `if dark_mode` branch at the call site.
    - `identity_line: Option<&str>` renders as a small `typography.ui`/`ink_secondary` line below the numbers when `Some` (Main List's callsign/type/route subline); omitted entirely when `None` (Aircraft Detail — identity is already shown in the panel's own header).
    - **No Confidence badge, no right-side status column** (AC #4) — the mockups' "HIGH CONFIDENCE / UPDATED 4s AGO" corner is FR-10/Story 3.2's job.
  - [x] Headless smoke test via `egui::__run_test_ui`, mirroring `main_list::render_does_not_panic_for_any_state`/`detail::render_does_not_panic` — cover both a `Some(elevation)` and `None` elevation call, and both `Some`/`None` identity_line.

- [x] Task 3: Wire the callout into the Main List (AC: #1, #3, #7, #8)
  - [x] In `main_list::render`, after `ranked` is computed (already exists) and before the per-row loop: if `ranked` is non-empty, take `ranked[0]` (already sorted descending by Visibility Score — "top-ranked" *is* index 0, no new sort needed), compute `domain::elevation_deg(observer.altitude_m, ranked[0].aircraft.altitude_ft, ranked[0].distance_km)`, and call `direction_callout::render(...)` with `label = "Direction Assistance · Top Ranked"` and an identity subline built the same way `render_row`'s existing secondary line already is (callsign · aircraft type · route via `domain::format_route`, `"—"` fallbacks).
  - [x] This reuses the `ranked` Vec `main_list::render` already computed internally — **no new `ranked_aircraft` call**. Renders inside the existing `ScrollArea` content (AC #7 — "persistent" means always-shown, not scroll-pinned), so it naturally doesn't render during Loading/Failed/Empty states (all of which `return` before `ranked` exists or when `ranked` is empty).
  - [x] `observer.altitude_m` is already in scope at this point in `render` (from the existing `ObserverLocationState::Resolved(observer)` match) — no signature change needed for `main_list::render` itself.

- [x] Task 4: Wire the callout into Aircraft Detail, plus a standalone Elevation Angle field (AC: #1, #3)
  - [x] Extend `detail::render`'s signature: add `observer_altitude_m: Option<f64>` as a new parameter (mirrors the exact precedent Story 1.5 set adding `observer_latitude`/`observer_longitude` for its own ETA calc — a necessary, documented signature evolution, not scope creep). Update the call site in `ui/mod.rs` to pass `observer.altitude_m`.
  - [x] Near the top of `detail::render`'s body — after the header/callsign, **before** the existing flat field-row list — compute `domain::elevation_deg(observer_altitude_m, aircraft.altitude_ft, ranked.distance_km)` and call `direction_callout::render(...)` with `label = "Direction Assistance"` (no "· Top Ranked" suffix) and `identity_line: None` (the panel's own header already shows callsign/registration/type).
  - [x] Add a new standalone `field_row(ui, &palette, "Elevation Angle", &format_elevation(elevation))` further down in the existing flat list, directly after the existing "Bearing" field — mirrors the mockup's Kinematics section, which keeps both the callout *and* individual Bearing/Elevation Angle fields side by side, not one or the other. Add a small `format_elevation(Option<f64>) -> String` helper (`"{:.0}°"` / `"—"`), same shape as the existing `format_eta`/`format_data_age` helpers.
  - [x] **Do not** reorganize the existing flat field-row list into the mockup's sectioned groups (Identification / Route / Kinematics / Data Freshness) — that's a broader visual restructuring outside this story's scope; only the two additions above.

- [ ] Task 5: Manual verification (AC: all)
  - [ ] `cargo build`, `cargo test`, `cargo clippy --all-targets`, `cargo fmt --check` all clean — same bar every prior story left the codebase at.
  - [ ] Run the release binary with a temp config (manual `[location]`, no API key): confirm no panic/hang across a several-second run. Same live-data carve-out every prior story took — the callout's real appearance against live aircraft can't be exercised without an API key; `elevation_deg`/`compass_direction_name` and the callout's render paths are unit/headless-tested instead.
  - [ ] Confirm cold start stays under NFR1's budget (<2s) — this story adds no new I/O or background work, only render-path additions, so no cold-start impact is expected.

## Dev Notes

- **The elevation formula is exact, not an approximation.** `atan2(vertical_diff_m, horizontal_distance_m)` is the textbook definition of elevation/altitude angle in a local horizontal coordinate system — this app already treats Earth as locally flat for `distance_km`'s haversine calculation too (a consistent simplification, not a new one), and Earth-curvature/atmospheric-refraction corrections are legitimately negligible at spotting-app ranges (tens of km, not hundreds). AC #2's "±3° accuracy" requirement is satisfied by correct implementation, not by a special approximation-error budget.
- **Two independent unresolved conflicts between the mockups and DESIGN.md's own declared tokens, both resolved in the spine's favor per this project's established rule ("spines win on conflict with any mock" — EXPERIENCE.md's own stated principle, already invoked by Stories 1.4 and 1.5):**
  1. The callout's number size: Main List's mockup uses 34px, Aircraft Detail's mockup uses 28px — neither matches DESIGN.md's declared `components.direction-callout.number-font: {typography.data-lg}` (22px), and the two mockups don't even agree with *each other*. Use `typography.data-lg` (22px) in both placements.
  2. The mockups both show a "HIGH CONFIDENCE" badge next to the callout — that's FR-10 (Prediction Confidence), explicitly Story 3.2's job, not built here (AC #4).
- **Observer-altitude default is a real design decision, not a gap.** `Config.observer_altitude_m`/`ports::Location.altitude_m` are `Option<f64>`, defaulting to `None` since Story 1.2 (most users won't configure this). Elevation angle still computes using sea level (`0.0`) as the fallback — flagged explicitly (AC #6) rather than silently producing a slightly-off elevation with no documentation of why.
- **"Persistent" is an EXPERIENCE.md word, not a literal scroll-pinning spec.** Resolved as "always rendered, no click required" (Task 3) — see AC #7's full reasoning. Revisit only if a future story or user feedback specifically asks for sticky/pinned behavior.
- **The Main List callout's identity subline goes beyond the epics.md AC's literal text** (which only mentions "look direction and elevation angle"), but both mockups include it and it's the only way to know *which* aircraft "top-ranked" refers to. Same class of judgment call Story 1.5 made adding the Detail panel's callsign header beyond AC #1's literal field list — low-cost, mockup-supported, not a new component.
- **AD-4 compliance:** `elevation_deg`/`compass_direction_name` are pure `domain/` functions (`f64`/`Option<f64>` in, no I/O, no provider awareness) — exactly the "elevation/bearing calc lives in `domain/`" placement the architecture's Capability → Architecture Map already specifies for Spotting/Direction Assistance (FR-12, FR-13).
- **No new dependency needed** — `atan2`/`to_degrees` are `f64`/`std` methods, same "don't add a crate for simple trig" discipline `bearing_deg`/`distance_km` already established in Story 1.4.
- **Compass View (FR-13, Story 2.2) is explicitly out of scope** (AC #5) but will reuse `direction_callout.rs`'s underlying data (`elevation_deg`, `compass_direction_name`) once built — worth keeping the domain functions' signatures stable for that reuse, not a reason to over-build them now.

### Project Structure Notes

- New: `src/ui/direction_callout.rs` (justified deviation from the architecture's literal Structural Seed list — see Task 2's reasoning). Modified: `src/domain/mod.rs` (two new pure functions), `src/ui/main_list.rs` (callout wiring, no signature change), `src/ui/detail.rs` (callout wiring + new Elevation Angle field, `render`'s signature gains `observer_altitude_m`), `src/ui/mod.rs` (pass `observer.altitude_m` through to `detail::render`, add `mod direction_callout;`).
- No new top-level modules, no new dependencies.

### Testing Standards Summary

- Continues the established pattern: `#[cfg(test)] mod tests` colocated in the file under test.
- Highest-value tests are on the pure `domain::elevation_deg`/`compass_direction_name` functions — fully unit-testable with zero I/O or egui dependency, same as every prior story's pure-function tests.
- `direction_callout::render`'s egui-rendering seam gets a headless `egui::__run_test_ui` smoke test (the pattern Story 1.4's code review introduced, Story 1.5 continued) — a real interaction-simulation test isn't warranted here since the callout has no clickable elements of its own (unlike Story 1.5's row-click/close-button, which *did* get real synthetic-click tests during its review).
- No CI gate required (architecture Deployment & Environments) — same as every prior story.

### References

- [Source: epics.md Epic 2 / Story 2.1] — acceptance criteria origin (verbatim single Given/When/Then pair, restructured into a numbered list here with five added explicit scope-boundary/design-decision ACs, mirroring every prior story's pattern).
- [Source: prd.md FR-12] — bearing/elevation guidance description and the ±5°/±3° accuracy tolerance (§11 Assumptions Index, confirmed).
- [Source: prd.md Glossary "Elevation Angle"/"Direction Assistance"] — term definitions.
- [Source: addendum.md "Altitude-to-Elevation computation"] — the only prose describing the elevation formula's inputs (altitude, distance, observer altitude); no concrete formula given, this story originates one.
- [Source: ARCHITECTURE-SPINE.md AD-4] — pure domain-function placement rule for scoring/prediction/direction-assistance calculations.
- [Source: ARCHITECTURE-SPINE.md Capability → Architecture Map] — "Spotting / Direction Assistance (FR-12, FR-13) | domain/ (elevation/bearing calc), ui/detail.rs, ui/compass.rs | AD-4".
- [Source: DESIGN.md components.direction-callout] — background/accent/number-font/radius token definitions.
- [Source: EXPERIENCE.md Component Patterns, "Direction callout"] — "present on Aircraft Detail and as a persistent 'currently top-ranked aircraft' callout on Main List".
- [Source: EXPERIENCE.md Key Flows UJ-1] — "he doesn't even need to click: the persistent Direction Callout already reads 'Look Northwest, 38°, Elevation 29°'" — confirms the Main List callout must not require a click.
- [Source: mockups/key-main-list.html, mockups/key-aircraft-detail.html] — visual reference for the callout's layout/copy in both placements; both mockups' number-size and Confidence-badge inclusion are explicitly overridden per Dev Notes above (spine wins on conflict).
- [Source: 1-5-aircraft-detail-pane.md Dev Notes, Review Findings] — "No Direction Callout (Story 2.1)... not this story's job" (Story 1.5's own explicit exclusion, confirming this is genuinely new work); the `domain::format_route`/shared-helper-extraction precedent this story's Task 2 follows.
- [Source: 1-4-nearby-aircraft-list-ranked-by-visibility-score.md AC #8] — "Confidence badges, click-to-Detail, and the persistent Direction Callout all appear in the Main List mockup but are NOT this story's job" — the other half of this story's own explicit origin.

### Previous Story Intelligence (from Story 1.5)

- `RankedAircraft` (`src/ui/main_list.rs`): `{ aircraft: NormalizedAircraft, distance_km: f64, bearing_deg: f64, visibility_score: f64 }`, produced by `ranked_aircraft(snapshot, observer_latitude, observer_longitude, detection_radius_km) -> Vec<RankedAircraft>` — already sorted descending by score, already deduplicated by `icao_hex`, already filtered to the configured radius. `ranked[0]` (when non-empty) *is* the top-ranked aircraft; this story doesn't need to re-derive that.
- `detail::render`'s current signature (before this story): `(ui: &mut egui::Ui, dark_mode: bool, ranked: &RankedAircraft, observer_latitude: f64, observer_longitude: f64) -> bool`. Task 4 extends this with one more parameter (`observer_altitude_m: Option<f64>`) — same kind of necessary extension Story 1.5 itself made to add ETA support.
- `domain::format_route(origin: Option<&str>, destination: Option<&str>) -> String` already exists (extracted during Story 1.5's own code review) — reuse directly for Task 3's identity subline, don't reinvent.
- `app::Location`/`ports::Location` re-export pattern (`pub use crate::ports::Location;` in `app/mod.rs`) is the established way `ui/` accesses `ports::`-originating types without violating AD-1 — `Location.altitude_m` is already accessible this way, no new re-export needed.
- Review-cycle lessons carried forward: verify egui APIs against the actual installed crate source before using them (this story doesn't need any new egui API beyond what Stories 1.4/1.5 already verified — `Frame`, `RichText`, `font_id_*`, `Palette::for_theme`); extract a shared helper the first time duplication would otherwise occur, don't wait for a second occurrence to get flagged in review (Task 2's whole reason for existing); a genuinely ambiguous spec term ("persistent") gets an explicit interpretive decision recorded in Dev Notes, not silently picked.
- `cargo build` / `cargo test` (91/91) / `cargo clippy --all-targets` / `cargo fmt --check` all clean as of Story 1.5's last review pass. Keep it that way.

### Git Intelligence Summary

- Recent commit style: `13c0a97 Implement Story 1.4 and Story 1.5: nearby aircraft list and detail pane` — imperative-mood summary line, multi-paragraph body (what → why → review-fixes-applied), `Co-Authored-By: Claude Sonnet 5 <noreply@anthropic.com>` trailer. Follow the same shape for this story's eventual commit.

## Dev Agent Record

### Agent Model Used

### Debug Log References

### Completion Notes List

### File List
