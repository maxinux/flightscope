---
baseline_commit: cefeee19b536eb33ce8253bf59628a4519707c48
---

# Story 1.5: Aircraft Detail Pane

Status: review

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a user,
I want to select any aircraft and see its full identification info,
so that I have everything I need to positively identify it.

## Acceptance Criteria

1. Given the Main List is showing aircraft (Story 1.4), when the user clicks a row, then an Aircraft Detail side-panel opens showing registration, owner, manufacturer, type, operator, origin, destination, distance, bearing, altitude, speed, heading, vertical speed, ETA overhead, and Data Age (FR3) — the Main List stays visible (and scrollable) behind it, not a navigation push.
2. Closing the panel (an explicit close affordance) returns to the list without losing scroll position.
3. **Explicit scope boundary (not a silent gap):** `owner`, `manufacturer`, `operator`, `origin`, and `destination` all render as `"—"` — none of ADS-B Exchange's live feed carries them (Story 1.3's confirmed scope boundary), and "owner" specifically has no data source named anywhere in any planning document at all (not even the addendum's own Normalized Aircraft Data Model). Populating any of these needs a future metadata-enrichment source, not this story.
4. **Explicit scope boundary:** photo is omitted entirely — the architecture spine's own Deferred section confirms no photo provider is named or planned anywhere; FR3 itself hedges this field as "optionally, when available," so omission is fully spec-compliant, unlike the unconditional fields in AC #3.
5. **Explicit design decision (not an oversight):** "ETA overhead" is computed by a documented first-pass geometric formula — distance ÷ the aircraft's closing-speed component along its heading toward the observer — using only data already available today (ground speed, heading, computed bearing/distance). This is **not** the same thing as architecture AD-4's future `PredictionEngine::predict`/`Prediction.eta` (Story 3.1), which projects a *stale* aircraft's *current* position from a delayed fix — a different problem. If the aircraft isn't closing on the observer (level or receding), ETA renders as `"—"` rather than a nonsensical negative/infinite value.
6. **Explicit scope boundary:** no Direction Callout (FR-12/Story 2.1) and no Confidence badge (FR-10/Story 3.2) are built into the Detail panel yet, even though later stories' own ACs describe them appearing there — this story only needs to leave room, not build them.
7. **Explicit scope boundary:** the "selected aircraft" is ephemeral UI-local state (architecture AD-2's own "expanded panels" exemption), not `app/`-owned durable state. If the selected aircraft disappears entirely from the live snapshot (not just filtered by radius), the panel auto-closes — Story 3.5's own AC text ("...rather than auto-closing") confirms this auto-close is the understood baseline behavior it later upgrades to "stays open with last-known data," not something this story needs to solve.

## Tasks / Subtasks

- [x] Task 1: Add `eta_overhead_minutes` (and a small `data_age_seconds` helper) to `src/domain/mod.rs` (AC: #5, #1's Data Age field)
  - [x] **No ETA formula exists anywhere in planning docs** — flagged explicitly during story creation as a genuine gap, not resolvable by re-reading docs. This task originates a first-pass geometric formula, the same way Story 1.4 originated Visibility Score
  - [x] Add `pub fn eta_overhead_minutes(aircraft: &NormalizedAircraft, observer_latitude: f64, observer_longitude: f64) -> Option<f64>`:
    - `None` if `aircraft.ground_speed_kt` or `aircraft.heading_deg` is `None` — can't compute a closing speed without both
    - Compute `bearing_to_aircraft = bearing_deg(observer, aircraft)`, then `bearing_from_aircraft_to_observer = (bearing_to_aircraft + 180.0) % 360.0` (the same pattern `visibility_score`'s `approaching_score` already uses)
    - `angular_diff = angular_difference(aircraft.heading_deg, bearing_from_aircraft_to_observer)` — reuse the existing private `angular_difference` helper directly (same module)
    - `closing_speed_kmh = ground_speed_kt * 1.852 * angular_diff.to_radians().cos()` (1 knot = 1.852 km/h; `cos(0°)` = full speed when heading directly at the observer, `cos(90°)` = 0 when tangential, negative when receding)
    - If `closing_speed_kmh <= 0.0`, return `None` (not actually approaching — level pass or receding; don't render a nonsensical negative/infinite ETA)
    - Otherwise `Some((distance_km(observer, aircraft) / closing_speed_kmh) * 60.0)` (minutes)
  - [x] Add `pub fn data_age_seconds(aircraft: &NormalizedAircraft) -> f64` — extracts the `chrono::Utc::now().signed_duration_since(aircraft.data_timestamp)...` pattern already inlined once in `visibility_score`'s `freshness_score` calculation into its own small reusable function, so Detail can display it without duplicating the same math a second time. Leave `visibility_score`'s own inline calculation as-is — don't refactor working, already-tested code just to force reuse; this new function is for Detail's own need
  - [x] **Thoroughly unit-testable:** an aircraft heading directly at the observer (ETA = distance/speed exactly), heading directly away (`None`), heading perpendicular/tangential (`None`, closing speed ≈ 0), missing ground speed or heading (`None`), and `data_age_seconds` against a known elapsed duration
- [x] Task 2: Add click-to-select to the Main List (AC: #1's row-click trigger)
  - [x] **No click handler exists anywhere in the current code** — Story 1.4's own AC #8 explicitly excluded this ("no click-to-select/Aircraft Detail overlay (Story 1.5)"); `src/ui/main_list.rs`'s `render_row` is currently pure display with no `Sense::click()`/`.clicked()` anywhere
  - [x] Change `pub fn render(...) -> ()` to `pub fn render(...) -> Option<String>` — returns the `icao_hex` of a row clicked *this frame*, `None` on every other frame. In the per-row loop, get an interactive `Response` for each row's `row_rect` (e.g. `ui.interact(row_rect, egui::Id::new(("main_list_row_click", entry.aircraft.icao_hex.as_str())), egui::Sense::click())`) and check `.clicked()`; accumulate into a `let mut clicked_hex: Option<String> = None;` across the loop, returned at the end
  - [x] `render_row` itself doesn't need to change signature — click sensing wraps around it in the per-row loop where `scope_builder`/`row_rect` already live, not inside `render_row`'s own drawing code
- [x] Task 3: Build the Aircraft Detail panel (AC: #1, #2, #3, #4, #5, #6)
  - [x] New `src/ui/detail.rs` (the architecture's own Structural Seed names this file explicitly, sibling to `main_list.rs`). No `{components.detail-panel}` DESIGN.md token exists — this task originates the panel's visual composition (same "no spec exists, this story originates it" pattern Story 1.4 hit for Visibility Score): background `theme::colors::SURFACE_OVERLAY`(`_LIGHT`) via `theme::Palette::for_theme` (DESIGN.md's own prose: "list rows and the selected/detail state sit one and two steps up from base" — `surface-base` → `surface-raised` [list rows] → `surface-overlay` [Detail]), `theme::spacing::GUTTER` padding, `theme::rounding::MD` corners, no shadow (consistent with every other surface in this app)
  - [x] Render as `egui::Panel::right("aircraft_detail_panel").frame(...).show_inside(ui, |ui| {...})` — called on the same outer `ui` `FlightScopeApp::ui()` already has, positioned **between** the existing top panel and the central panel (panels claim screen space in the order they're added; `CentralPanel` must stay last since it claims all remaining space). A side panel, not a floating `Window`/`Area` overlay — this keeps the Main List's own `ScrollArea` completely undisturbed (AC #2's scroll-position requirement), since panels are independent siblings in egui's layout, not layered/z-ordered content that would require preserving state across a widget being torn down and rebuilt
  - [x] `pub fn render(ui: &mut egui::Ui, dark_mode: bool, ranked: &main_list::RankedAircraft) -> bool` — returns whether the close button was clicked this frame. Show a "✕ Close" button/label at the top, then each field: registration/owner/manufacturer/type/operator (owner/manufacturer/operator always `"—"`, AC #3), origin→destination (always `"—"`, AC #3), distance (`ranked.distance_km`, already computed), bearing (`domain::compass_abbreviation`/`ranked.bearing_deg`, matching Main List's row style), altitude/speed/heading/vertical speed (from `ranked.aircraft`, `"—"` when `None`), ETA overhead (`domain::eta_overhead_minutes(...)`, formatted as e.g. `"4.2 min"` or `"—"` when `None`, AC #5), Data Age (`domain::data_age_seconds(...)`, formatted as a short human string e.g. `"12s ago"`/`"3m ago"`). No photo section at all (AC #4), no Direction Callout, no Confidence badge (AC #6)
  - [x] Use `theme::colors`/`theme::spacing`/`theme::rounding`/`theme::font_id_*`/`theme::Palette::for_theme` throughout — same discipline every prior story followed, don't invent new ad hoc styling
- [x] Task 4: Wire `FlightScopeApp` — selection state, click handling, auto-close (AC: #1, #2, #7)
  - [x] `src/ui/mod.rs`: add `selected_icao_hex: Option<String>` field to `FlightScopeApp` (ephemeral UI-local, architecture AD-2's own "expanded panels" exemption — no `app/`-owned state needed, don't build one speculatively for Story 3.5's future durability need)
  - [x] In `ui()`, after locking+cloning `aircraft_snapshot`/`observer_location` (already established): if `observer_location` is `Resolved`, compute `ranked = main_list::ranked_aircraft(&snapshot, observer.latitude, observer.longitude, self.detection_radius_km)` (this is a second call alongside the one `main_list::render` already makes internally — a deliberate, acknowledged redundancy, not an oversight: Story 1.4's review already flagged and deferred this exact double-computation as low-priority at this app's realistic scale, and avoiding it here would require a larger refactor of `main_list::render`'s signature that isn't otherwise justified by this story's scope)
  - [x] Look up `self.selected_icao_hex` against `ranked`: if found, call `detail::render(...)` (between the top panel and central panel, per Task 3) and clear `selected_icao_hex` if it returns `true` (close clicked, AC #2). If `selected_icao_hex` is `Some` but not found in `ranked` (or `observer_location` isn't `Resolved` at all), clear it — this is the AC #7 auto-close behavior, not an error case to handle specially
  - [x] Capture `main_list::render(...)`'s new `Option<String>` return value (Task 2): if `Some(hex)`, set `self.selected_icao_hex = Some(hex)` (AC #1's click-to-open trigger)
- [x] Task 5: Manual verification (AC: all)
  - [x] `cargo build`, `cargo test`, `cargo clippy --all-targets`, `cargo fmt --check` all clean — same bar every prior story left the codebase at
  - [x] Run the release binary with a temp config (manual `[location]`, no API key, same as every prior story's verification): confirm no panic/hang across a several-second run. Without a real API key there's no live aircraft data to click on, so the actual open/select/close interaction can't be exercised end-to-end in this environment — same carve-out prior stories gave their own live-data-dependent verification. `eta_overhead_minutes`/`data_age_seconds`/`ranked_aircraft`'s click-return-value logic are unit-tested instead
  - [x] Confirm cold start stays under NFR1's budget — this story adds no new I/O or background work, only render-path additions, so no cold-start impact is expected, and the release binary launched and reached its live event loop immediately, well within the 2s budget

## Dev Notes

- **This story's field-coverage gaps were flagged explicitly during story creation, not discovered mid-implementation:** "owner" has zero data source in any planning document (not the PRD, not the addendum's own Normalized Aircraft Data Model, nothing) — treat it exactly like manufacturer/operator/origin/destination (AC #3). "ETA overhead" also has no formula anywhere — Task 1 originates one, deliberately distinct from AD-4's future `Prediction.eta` (see AC #5's reasoning). "Photo" has zero data source, confirmed by the architecture spine's own Deferred section, and FR3 itself hedges it as optional (AC #4).
- **No `{components.detail-panel}` DESIGN.md token exists** — Task 3 originates the panel's visual composition from the closest concrete signal available (DESIGN.md's own prose about surface-tone depth steps), the same "no spec exists, this story originates it" situation Story 1.4 hit for Visibility Score and the bearing-indicator styling.
- **Side panel, not a floating overlay/Window** — a deliberate choice to keep the Main List's `ScrollArea` completely undisturbed (AC #2), since egui panels are independent layout siblings rather than layered content requiring explicit state preservation across teardown/rebuild. "Overlay/side-panel" language is used interchangeably throughout the UX docs (epics.md AC, EXPERIENCE.md IA table, EXPERIENCE.md Component Patterns) — neither is more "correct" than the other per those docs, so this is this story's own implementation call, not a deviation from a locked spec.
- **Selection state is ephemeral UI-local, not `app/`-owned** — architecture AD-2 explicitly exempts "expanded panels" from its single-mutable-state-owner rule. Story 3.5's own AC text (which describes a selected-but-vanished aircraft's panel "...rather than auto-closing") confirms auto-close is the understood default behavior a future story upgrades, not a gap this story needs to close. Don't build a durable, hex-keyed "last-known aircraft" cache mechanism now — that's explicitly Story 3.5's job, and nothing in `AircraftStateManager` currently retains aircraft that drop out of the live feed entirely (as opposed to being filtered by radius), so building this prematurely would need more infrastructure than this story's scope justifies.
- **AD-1 compliance:** `NormalizedAircraft`/`domain::` functions are already imported directly into `ui/` throughout the existing codebase (established, not something this story changes) — the AD-1 rule Story 1.4's code review actually enforced was specifically about `ports::` types, fixed via the `app::Location`/`app::ObserverLocationState` re-export pattern. This story introduces no new `ports::`-originating types into `ui/`, so that pattern doesn't need to be extended further here.
- **`ranked_aircraft` gets called twice per frame once Detail is open** (once by `main_list::render` internally, once by `ui/mod.rs` to look up the selected aircraft's fresh data) — a deliberate, acknowledged redundancy, not an oversight. Story 1.4's code review already flagged and deferred the exact same kind of redundant computation as low-priority at this app's realistic scale (small aircraft counts); this story accepts the same trade-off rather than restructuring `main_list::render`'s signature for a marginal, unmeasured performance gain.
- **NFR4's real current default is 300–3600s** (Story 1.3's code-review-driven deviation from the PRD's literal 1–5s text) — irrelevant to this story's own scope, noted only for consistency since prior stories' Dev Notes have carried this reminder forward.

### Project Structure Notes

- New: `src/ui/detail.rs` (per the architecture's Structural Seed, which already names this file). Modified: `src/domain/mod.rs` (two new pure functions), `src/ui/main_list.rs` (`render`'s new `Option<String>` return value), `src/ui/mod.rs` (`selected_icao_hex` field, wiring).
- No new top-level modules, no new dependencies.

### Testing Standards Summary

- Continues the established pattern: `#[cfg(test)] mod tests` colocated in the file under test.
- The highest-value tests are on the pure `domain::eta_overhead_minutes`/`data_age_seconds` functions — fully unit-testable with zero I/O or egui dependency, same as every prior story's pure-function tests.
- `main_list::render`'s new click-detection return value and `detail::render`'s close-button return value are egui-rendering-adjacent and follow the same carve-out every prior story gave its own untestable seam — a headless `egui::__run_test_ui` smoke test (the pattern Story 1.4's code review introduced) is worth adding if it can assert the return value without needing real click input simulation; if simulating a click through `__run_test_ui` isn't straightforward, a smoke test that the panel renders without panicking (mirroring Story 1.4's `render_does_not_panic_for_any_state`) is an acceptable fallback — don't force a synthetic-click test that fights the test harness for marginal value.
- No CI gate required (architecture Deployment & Environments) — same as every prior story.

### References

- [Source: epics.md Epic 1 / Story 1.5] — acceptance criteria origin (verbatim single Given/When/Then pair, restructured into a numbered list here with five added explicit scope-boundary/design-decision ACs, mirroring Stories 1.2–1.4's pattern).
- [Source: prd.md FR-3] — the full detail-pane field list, verbatim, including the two genuinely unsourced fields ("owner", "ETA overhead") this story had to make explicit decisions about.
- [Source: addendum.md "Normalized Aircraft Data Model" and "Screen Concepts"] — confirms "owner" and "ETA overhead" don't appear in the proposed data model at all; the Detail-pane field list restated but with no new sourcing information.
- [Source: ARCHITECTURE-SPINE.md Structural Seed] — `ui/detail.rs` named explicitly as the intended file.
- [Source: ARCHITECTURE-SPINE.md AD-2] — "expanded panels" as an explicit example of ephemeral, `ui/`-local state exempt from `app/`'s single-mutable-state-owner rule.
- [Source: ARCHITECTURE-SPINE.md AD-1] — `ui/` dependency-direction rule; the `ports::`-specific interpretation already established by Story 1.4's code review.
- [Source: ARCHITECTURE-SPINE.md Deferred section] — "no photo provider named or specified anywhere in the PRD" (AC #4's basis).
- [Source: EXPERIENCE.md Information Architecture / Component Patterns] — "a modal/side-panel, not a navigation stack push"; "side panel or overlay, list stays visible/scrollable behind it."
- [Source: EXPERIENCE.md State Patterns, UX-DR15] — the selected-aircraft-drops-from-feed pattern, confirming auto-close is this story's correct baseline (Story 3.5 upgrades it later).
- [Source: DESIGN.md Elevation & Depth prose] — "list rows and the selected/detail state sit one and two steps up from base" (Task 3's `surface-overlay` color basis).
- [Source: 1-4-nearby-aircraft-list-ranked-by-visibility-score.md AC #8, Dev Notes] — the explicit exclusion of click-to-select/Detail from Story 1.4, confirming this is genuinely new work.

### Previous Story Intelligence (from Story 1.4)

- `RankedAircraft` (`src/ui/main_list.rs`) as of Story 1.4: `{ aircraft: NormalizedAircraft, distance_km: f64, bearing_deg: f64, visibility_score: f64 }`, produced by `pub fn ranked_aircraft(snapshot, observer_latitude, observer_longitude, detection_radius_km) -> Vec<RankedAircraft>` (already deduplicates by `icao_hex`, already filters to the configured radius, already sorted descending by score) — Task 3/4 reuse this directly, no new aggregation type needed.
- `FlightScopeApp` (`src/ui/mod.rs`) as of Story 1.4: `{ dark_mode: bool, aircraft_snapshot: Arc<Mutex<Vec<NormalizedAircraft>>>, observer_location: Arc<Mutex<ObserverLocationState>>, detection_radius_km: f64 }`, requests a 1-second repaint cadence every frame (`ctx.request_repaint_after`), renders a top panel (title + theme toggle) then a central panel containing `main_list::render(...)` inside a `ScrollArea::vertical()`.
- `app::ObserverLocationState` (`src/app/mod.rs`) as of Story 1.4: `Pending | Resolved(Location) | Failed` — `Location` itself is re-exported from `app::Location` (`pub use crate::ports::Location;`), the established pattern for any `ports::`-originating type `ui/` needs.
- Review-cycle lessons carried forward: don't add a dependency before something actually needs it (no new crate for this story either); a genuinely redundant computation that's already been reviewed-and-deferred once doesn't need re-litigating a second time (`ranked_aircraft`'s double-call); an untested egui-rendering seam should get at least a headless smoke test where practical, same discipline Story 1.4's code review introduced via `egui::__run_test_ui`.
- `cargo build` / `cargo test` (77/77) / `cargo clippy --all-targets` / `cargo fmt --check` all clean as of Story 1.4's last review pass. Keep it that way.

### Git Intelligence Summary

- Recent commit style: `cefeee1 Create Story 1.4: nearby aircraft list ranked by visibility score` — imperative-mood single-line summary, multi-paragraph body (what → why → review-fixes-applied if any), `Co-Authored-By: Claude Sonnet 5 <noreply@anthropic.com>` trailer. Follow the same shape for this story's eventual commit.

## Change Log

- 2026-07-22: Story implemented — a first-pass geometric `domain::eta_overhead_minutes` formula (deliberately distinct from architecture AD-4's future `PredictionEngine`) plus a small `data_age_seconds` helper, click-to-select wired into `ui/main_list.rs`'s row rendering, a new `ui/detail.rs` Aircraft Detail side panel covering the full FR3 field list with the story's explicit `"—"` scope boundaries for unsourced fields, and `FlightScopeApp` wiring in `ui/mod.rs` with ephemeral `selected_icao_hex` state and AC #7's auto-close behavior. Self-caught and fixed a floating-point domain-boundary bug at the 90°-tangential-heading case during test-writing. Manually verified with a temp manual-location config, no API key: clean 8-second run, no panic/hang; real click-through-to-Detail interaction against live data isn't exercisable in this environment and is covered by unit/headless-smoke tests instead. Status: `ready-for-dev` → `review`.

## Dev Agent Record

### Agent Model Used

Claude Sonnet 5 (claude-sonnet-5)

### Debug Log References

- Self-caught floating-point domain-boundary bug in `eta_overhead_minutes`: `cos(90°)` isn't exactly `0.0` in `f64` (it's `~6.12e-17`), so the original `closing_speed_kmh <= 0.0` guard let near-tangential headings through as a `Some(astronomically_large_eta)`. Fixed by checking `angular_diff >= 90.0` as a semantic angle guard before computing `cos()`, caught by `eta_overhead_minutes_tangential_heading_is_none`.
- `cargo fmt --check` failed on a pre-existing long `assert!` line in `domain::tests::eta_overhead_minutes_heading_directly_at_observer_is_distance_over_speed` (from Task 1's own test authoring, not from Task 4's changes); `cargo fmt` reformatted it to a multi-line call, re-verified with `cargo test`.
- `cargo build` / `cargo test` (87/87) / `cargo clippy --all-targets` / `cargo fmt --check` all clean.
- Manual run: `./target/release/flightscope` launched with a temp `XDG_CONFIG_HOME` pointing at a manual `[location]` config (Denver coordinates), no API key, ran 8s under `timeout` with no panic (only a benign informational `radv is not a conformant Vulkan implementation` warning from the graphics driver, unrelated to this story).

### Completion Notes List

- Implemented `domain::eta_overhead_minutes` and `domain::data_age_seconds` (Task 1), click-to-select return value on `main_list::render` (Task 2), the new `src/ui/detail.rs` Aircraft Detail side panel (Task 3), and wired `FlightScopeApp` in `src/ui/mod.rs` with `selected_icao_hex` state, Detail-panel rendering ahead of the central panel, and AC #7's auto-close logic (Task 4).
- All 7 ACs satisfied: side-panel-not-navigation-push with full field list (#1), close-without-losing-scroll (#2, panels are independent layout siblings so `ScrollArea` state is untouched), explicit `"—"` for unsourced fields (#3), no photo section (#4), first-pass geometric ETA formula distinct from future `PredictionEngine` (#5), no Direction Callout/Confidence badge (#6), ephemeral UI-local selection state with auto-close (#7).
- `ranked_aircraft` is deliberately called twice per frame once Detail is open (once inside `main_list::render`, once in `ui/mod.rs`'s selection lookup) — an accepted, documented redundancy consistent with a trade-off Story 1.4's review already flagged and deferred at this app's realistic scale.
- No live API key available in this environment, so the actual click-to-open/close interaction couldn't be exercised end-to-end against real aircraft data; covered instead by unit/headless-smoke tests (`main_list`'s dedup/click-return tests, `detail`'s render-does-not-panic smoke test) and by the clean manual run confirming no panic/hang.

### File List

- `src/domain/mod.rs` (modified — `eta_overhead_minutes`, `data_age_seconds`, tests)
- `src/ui/main_list.rs` (modified — `render` returns `Option<String>` on row click, tests)
- `src/ui/detail.rs` (new — Aircraft Detail side panel)
- `src/ui/mod.rs` (modified — `selected_icao_hex` field, Detail-panel wiring, auto-close logic)
