# Story 1.4: Nearby Aircraft List Ranked by Visibility Score

Status: ready-for-dev

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a user,
I want to see aircraft within my detection radius ranked by how likely I am to actually spot them,
so that the most findable aircraft is always at the top.

## Acceptance Criteria

1. Given aircraft data is being fetched (Story 1.3) for a configured location/radius (Story 1.2), when the Main List renders, then every aircraft within the Detection Radius appears as a list row (UX-DR4) showing callsign/airline, type, route, altitude, distance, and a bearing indicator (FR1).
2. Rows are sorted by Visibility Score — distance, altitude, bearing, heading-toward-observer, brightness estimate, Data Age (FR2) — not raw distance.
3. A farther, higher, unobstructed-heading aircraft ranks above a closer, low, receding one (the epic's own worked example: 20,000 ft / 12 mi outranks 900 ft / behind terrain).
4. The list re-sorts live with animated (not instant-snap) position changes as scores shift between refresh cycles.
5. With zero aircraft in radius, the list shows the factual empty-state message plus the current Detection Radius (UX-DR14).
6. Main List is the default view on launch (UX-DR10) — trivially true right now since it's the only view that exists (Compass View/Settings are later epics); no view-switching infrastructure is needed for this AC.
7. **Explicit scope boundary (not a silent gap):** `NormalizedAircraft`'s `airline`, `origin`, and `destination` fields are always `None` as of Story 1.3 (no metadata-enrichment source exists yet) — rows render a placeholder (`"—"`) for airline/route rather than fabricating data. Populating them is a future story's job.
8. **Explicit scope boundary:** no confidence badge (FR-10/Story 3.2), no click-to-select/Aircraft Detail overlay (Story 1.5), and no persistent Direction Callout (FR-12/Story 2.1) are built here, even though the Main List mockup shows some of these — per UX-DR18 ("spine text wins on conflict") and the epics.md FR Coverage Map, none of them are this story's AC.

## Tasks / Subtasks

- [ ] Task 1: Add pure `VisibilityScore`/geo functions to `src/domain/mod.rs` (AC: #2, #3, #1's bearing/distance display)
  - [ ] **No formula exists anywhere in planning docs** — PRD FR-2, the addendum, and the architecture spine all explicitly defer the exact weighting to "architecture/implementation" (addendum: *"intentionally left for architecture/implementation to originate a first-pass weighting (e.g. via a simple weighted sum, tuned empirically), not an oversight"*). This task originates it. Treat the weights below as the deliberate, documented first pass FR-2's own `[ASSUMPTION]` note already authorizes ("tunable constants set by the developer, not user-configurable in v1") — don't further gold-plate or second-guess them without new input
  - [ ] Add `pub fn distance_km(observer_lat: f64, observer_lon: f64, aircraft_lat: f64, aircraft_lon: f64) -> f64` — standard haversine formula (Earth radius 6371 km), no new dependency needed for this
  - [ ] Add `pub fn bearing_deg(observer_lat: f64, observer_lon: f64, aircraft_lat: f64, aircraft_lon: f64) -> f64` — standard initial-bearing (forward azimuth) formula, normalized to `[0, 360)`. Add `pub fn compass_abbreviation(bearing_deg: f64) -> &'static str` mapping to the 8-point compass rose (N/NE/E/SE/S/SW/W/NW) for row display (e.g. `"NW 318°"`, matching the Main List mockup's row style — no dedicated bearing-indicator DESIGN.md component exists, this plain-text form is the only concrete precedent, see Dev Notes)
  - [ ] Add `pub fn visibility_score(aircraft: &NormalizedAircraft, observer_latitude: f64, observer_longitude: f64, detection_radius_km: f64) -> f64` — pure function, `NormalizedAircraft` + observer state as input, no I/O (architecture AD-4). Take plain `f64` params for observer state, **not** `ports::Location` — `domain/` must not depend on `ports/` (that would reverse AD-1's dependency direction; `ports/mod.rs` already depends on `domain::NormalizedAircraft`, not the other way around)
  - [ ] The 6 named inputs (distance, altitude, bearing, heading-toward-observer, brightness estimate, Data Age) collapse to 4 independently-weighted subscores — document this reasoning inline as a doc comment, it's a real design decision, not an oversight: `bearing` is used internally to derive `heading-toward-observer` (is the aircraft heading toward or away from the observer?), not a standalone factor on its own; `brightness estimate` has no photometric/sun-position input anywhere in `NormalizedAircraft`, so it's approximated from altitude alone (higher = more likely in clear sky/sunlit/unobstructed, per the addendum's own framing of brightness+heading as line-of-sight proxies)
    - `altitude_score` (weight **0.35**, dominant — matches the epic's worked example): `min(altitude_ft / 40000.0, 1.0)`; `None` (e.g. on-ground or unknown) → `0.3` (low but not zero)
    - `distance_score` (weight **0.20**): `1.0 - min(distance_km / detection_radius_km, 1.0)` — normalized to the *user's own configured radius*, not a magic absolute constant, so it stays scale-appropriate whatever radius they've set
    - `approaching_score` (weight **0.20**, heading-toward-observer): bearing from aircraft to observer is `(bearing_deg(observer, aircraft) + 180.0) % 360.0`; angular difference between that and `aircraft.heading_deg` (in `[0, 180]`); score = `1.0 - (angular_diff / 180.0)` (1.0 = heading directly at observer, 0.0 = directly away); `None` heading → `0.5` (neutral)
    - `freshness_score` (weight **0.25**): `data_age_s = (now - aircraft.data_timestamp).num_milliseconds() as f64 / 1000.0`; `max(0.0, 1.0 - data_age_s / 60.0)` — full score under 1s old, decays to 0 by 60s old
    - Final score: `0.35*altitude_score + 0.20*distance_score + 0.20*approaching_score + 0.25*freshness_score` (weights sum to 1.0)
  - [ ] **Thoroughly unit-testable, this is the highest-value test coverage in this story:** known lat/lon pairs against known real-world distances/bearings (e.g. verify a due-north, due-east case each), the epic's own worked example (higher+farther+unobstructed-heading aircraft scores higher than closer+lower+receding), missing-altitude/missing-heading default behavior, freshness decay boundaries, distance normalization relative to a couple of different `detection_radius_km` values
- [ ] Task 2: Fix `AircraftStateManager`'s UI-unreachability and mutex-poisoning gap (AC: #1's enabling infrastructure)
  - [ ] **Real, confirmed gap, not hypothetical:** `src/main.rs`'s `start_aircraft_polling` currently constructs `AircraftStateManager` as a function-local variable with no return/storage path — nothing in `main()` or `FlightScopeApp` can reach its snapshot. This story is the first UI consumer, so this must be fixed, not deferred again
  - [ ] Add `pub fn snapshot_handle(&self) -> Arc<Mutex<Vec<NormalizedAircraft>>>` to `AircraftStateManager` in `src/app/mod.rs` (a cheap `Arc::clone` of the internal snapshot) — freely cloneable and shareable with `ui/`, without needing `AircraftStateManager` itself to be `Clone` or wrapped in an outer `Arc<Mutex<...>>` (which would be redundant double-locking)
  - [ ] **Fix the mutex-poison gap flagged in `deferred-work.md`'s Story 1.3 section** ("relevant once Story 1.4's UI reads `snapshot()` from the render loop" — that's now): replace `.lock().expect("snapshot mutex poisoned")` in both `snapshot()` and the poll loop's writer with `.lock().unwrap_or_else(|poisoned| poisoned.into_inner())` — recovers the last-known data instead of crashing the whole app if the polling thread ever panics while holding the lock. This is a one-line change per call site, not a redesign
  - [ ] Restructure `src/main.rs`: move `load_config_or_default()` to run **synchronously** in `main()` before `eframe::run_native` (it's a local file read, not network I/O — moving it off the background thread doesn't regress NFR1's cold-start budget the way moving *location resolution* would). Construct `AircraftStateManager` and get its `snapshot_handle()` synchronously too. Add a new `Arc<Mutex<Option<Location>>>` ("observer location, once known") constructed as `None`, cloned into the background thread and into `FlightScopeApp::new()`
  - [ ] The background thread (renamed from `resolve_and_log_location` to something like `resolve_and_start_polling`, taking `config`/the manager/the observer-location handle as params instead of loading config itself) still does exactly what Story 1.2/1.3 already established — resolve location via the FR4 fallback chain, then `start_polling(...)` — but now also writes the resolved `Location` into the shared `Arc<Mutex<Option<Location>>>` on success, so the UI can read it. Location resolution itself **stays async/backgrounded** — do not move it to run synchronously, that would reopen the exact cold-start regression Story 1.2's code review fixed
  - [ ] Pass the snapshot handle, the observer-location handle, and `config.detection_radius_km` (a plain `f64`, known synchronously — no need to wait on the background thread for this part) into `FlightScopeApp::new(cc, aircraft_snapshot, observer_location, detection_radius_km)`
- [ ] Task 3: Build the Main List (AC: #1, #2, #3, #4, #5, #7, #8)
  - [ ] New `src/ui/main_list.rs` (the architecture's own Structural Seed names this file explicitly). Factor the sortable, testable logic out of the untestable egui rendering, same "isolate the I/O-or-toolkit-adjacent part" discipline every prior story has used for its own untestable seam (GeoclueSource's D-Bus, ADS-B Exchange's live HTTP call): a plain `pub fn ranked_aircraft(snapshot: &[NormalizedAircraft], observer_latitude: f64, observer_longitude: f64, detection_radius_km: f64) -> Vec<RankedAircraft>` — where `RankedAircraft` bundles the source `NormalizedAircraft` plus its computed `distance_km`, `bearing_deg`, and `visibility_score` — filtered to `distance_km <= detection_radius_km` (AC #1: "within the Detection Radius") and sorted descending by score. **This function alone is directly unit-testable without touching egui at all**
  - [ ] Row rendering reads `RankedAircraft`: callsign (`typography.data`/`ink-primary`), a secondary line for airline/route/type/altitude (`typography.ui`/`ink-secondary`) — airline and route render `"—"` when `None` (AC #7, don't fabricate). Altitude in feet (aviation convention, matches `altitude_ft`'s own unit — this is a deliberate mixed-unit choice, distance stays in km matching `Config`'s established `detection_radius_km` unit, not the mockup's miles). Distance in km. Bearing via `domain::compass_abbreviation`/`bearing_deg` (e.g. `"NW 318°"`) — no confidence badge, no click handler (AC #8)
  - [ ] Use `theme::colors`/`theme::spacing`/`theme::rounding`/`theme::font_id_*`/`theme::Palette::for_theme` (already established in `theme.rs`) for row styling — don't invent new ad hoc colors/spacing
  - [ ] **Loading state** (observer location not yet resolved — `Arc<Mutex<Option<Location>>>` still `None`): brief skeleton-row placeholders in `surface-raised`, no spinner/logo splash (EXPERIENCE.md State Patterns: "PRD §7 targets <2s cold start, so a heavy loading state would be more noticeable than the load itself")
  - [ ] **Empty state** (location known, `ranked_aircraft(...)` returns zero rows): factual one-line message + current Detection Radius (AC #5, UX-DR14) — `format!("No aircraft within {detection_radius_km} km.")` (EXPERIENCE.md flags this exact copy as `[ASSUMPTION]`/placeholder, not a locked spec — reasonable to use as-is)
  - [ ] **Animated re-sort** (AC #4): use egui's `Context::animate_value_with_time` (or equivalent), keyed per row by `icao_hex`, to ease each row's vertical position toward its new sort-order slot when `ranked_aircraft`'s order changes between frames, rather than snapping instantly. EXPERIENCE.md itself flags exact duration/easing as unspecified implementation detail ("direction (animate, don't snap) is a UX decision, exact timing is implementation detail") — a short, unobtrusive ease is enough, don't over-engineer this for a hobby project
- [ ] Task 4: Wire `FlightScopeApp` to render the Main List (AC: #6)
  - [ ] `src/ui/mod.rs`: `FlightScopeApp` gains fields for the aircraft snapshot handle, the observer-location handle, and `detection_radius_km` (all passed into the new `FlightScopeApp::new` signature from Task 2). Replace the Story 1.1 placeholder (`"No aircraft within radius."` static label) with `main_list`'s real rendering in the central panel. `dark_mode`/the theme toggle stay exactly as Story 1.1 left them — out of scope here
  - [ ] Main List being "the default view" (AC #6) needs no new code — it's the only view `FlightScopeApp::ui` renders; Compass View/Settings don't exist until later epics, so there's nothing else it could default to. Don't build view-switching/tab infrastructure speculatively for views that don't exist yet
- [ ] Task 5: Manual verification (AC: all)
  - [ ] `cargo build`, `cargo test`, `cargo clippy --all-targets`, `cargo fmt --check` all clean — same bar every prior story left the codebase at
  - [ ] Run the release binary with a temp config setting a manual `[location]` (no Geoclue/gpsd on this dev machine, same as every prior story's verification) and **no ADS-B Exchange API key** (none available in this environment, same carve-out Story 1.3 documented): confirm the Main List shows its loading state briefly, then the empty-state message with the correct Detection Radius once location resolves and the first (key-less, `Unavailable`) fetch completes — this exercises the loading→empty transition even without real aircraft data
  - [ ] Confirm cold start stays under NFR1's 2s budget with the restructured (partly-synchronous) `main.rs` — config loading being synchronous now must not be perceptible; location resolution and aircraft polling must still be fully backgrounded
  - [ ] **Verifying real aircraft rows/re-sort animation/sort-order against live data requires a real ADS-B Exchange API key, which isn't available in this environment** — not a completion blocker, same status Story 1.3 gave its own live-data verification. `ranked_aircraft`'s sorting/filtering/scoring logic is thoroughly unit-tested instead (Task 1); if Billy gets a key later, this is worth a manual pass

## Dev Notes

- **No Visibility Score formula exists anywhere in planning docs — this story originates it, deliberately, not by oversight.** PRD FR-2's own `[ASSUMPTION]` note says exactly this: weights are "tunable constants set by the developer, not user-configurable in v1... deliberately deferred to architecture/implementation." The weights in Task 1 are a documented first pass; don't treat them as needing external sign-off, but don't silently reinvent them either without noting why in Completion Notes if this story changes them.
- **`AircraftStateManager` currently has no path to the UI — a real, confirmed bug in Story 1.3's wiring, not a hypothetical.** Verified directly by reading `src/main.rs`: `start_aircraft_polling`'s `manager` local goes out of scope with nothing ever returning/storing it. Task 2 fixes this as this story's own enabling infrastructure.
- **Mutex-poison recovery on `AircraftStateManager::snapshot()` is a `deferred-work.md` item that becomes live exactly at this story** ("relevant once Story 1.4's UI reads `snapshot()` from the render loop" — its own words). Task 2 fixes it; don't defer it again.
- **`domain/` must not depend on `ports/`.** `ports/mod.rs` already depends on `domain::NormalizedAircraft` (established in Story 1.3) — the dependency arrow points ports → domain. `visibility_score`/`distance_km`/`bearing_deg` take plain `f64` observer coordinates, not `ports::Location`, to avoid reversing that arrow (architecture AD-1).
- **No bearing-indicator DESIGN.md component exists.** Only the Main List mockup's plain-text `"NW 318°"` styling is a concrete precedent (no `{components.bearing-indicator}` token, no arrow/pointer glyph spec) — Task 1/3 use that plain-text form rather than inventing a new visual component nothing in DESIGN.md defines.
- **Route/airline being always-`None` is a real, confirmed data gap, not a display bug to "fix."** `NormalizedAircraft`'s `airline`/`origin`/`destination` fields are always `None` as of Story 1.3 (ADS-B Exchange's live feed doesn't carry them; no enrichment source exists). AC #7 makes the `"—"` placeholder an explicit, intentional scope boundary.
- **Confidence badges, click-to-Detail, and the persistent Direction Callout all appear in the Main List mockup but are NOT this story's job** (AC #8) — they belong to Story 3.2 (FR-10), Story 1.5, and Story 2.1 (FR-12) respectively. Per UX-DR18 ("spine text wins on conflict") and the epics.md FR Coverage Map, the mockup is a visual reference, not a locked scope expansion.
- **No new dependency needed for distance/bearing math** — haversine and initial-bearing are simple, well-known trig formulas; hand-rolling them with `f64`/`std` avoids pulling in a `geo`/`haversine` crate for something this small, consistent with this project's "don't add a dependency before you need it" discipline (carried since Story 1.1's review).
- **A known, accepted, low-risk gap not fixed by this story:** neither the observer's own resolved lat/lon nor `NormalizedAircraft`'s provider-supplied lat/lon are range/NaN-validated anywhere. `deferred-work.md`'s Story 1.2 entry on the *observer's* coordinates explicitly said "revisit when Main List renders them" — this story is that revisit, and the decision is **not** to add validation now: malformed coordinates would produce a visibly wrong (not crashing, not silently corrupting) distance/bearing on screen, which a user would immediately notice as obviously wrong. Worth a future defensive pass if it ever actually manifests, not before.
- **NFR4 says "1-5 second range"; the actual shipped default is 300-3600s** (Story 1.3's code-review-driven, disclosed deviation for ADS-B Exchange quota economics). Cite the real current behavior, not the PRD's stale literal number, anywhere this story references refresh cadence.

### Project Structure Notes

- New: `src/ui/main_list.rs` (per the architecture's Structural Seed, which already names this file). Modified: `src/domain/mod.rs` (adds the four pure functions), `src/app/mod.rs` (`snapshot_handle()`, poison-safe locking), `src/main.rs` (restructured startup wiring), `src/ui/mod.rs` (`FlightScopeApp`'s new fields/constructor, renders `main_list` instead of the Story 1.1 placeholder).
- No new top-level modules, no new dependencies.

### Testing Standards Summary

- Continues the established pattern: `#[cfg(test)] mod tests` colocated in the file under test.
- The highest-value tests this story can write are on the pure `domain/` functions (`distance_km`, `bearing_deg`, `compass_abbreviation`, `visibility_score`) and `main_list::ranked_aircraft` — all fully unit-testable with zero I/O or egui dependency, same as every prior story's fake-double-based `app/` tests.
- egui rendering itself (colors, layout, animation timing) can't be meaningfully unit-tested — same carve-out every prior story gave its own untestable seam (Geoclue's D-Bus I/O, ADS-B Exchange's live HTTP call); verify it manually (Task 5), say so explicitly in Completion Notes.
- No CI gate required (architecture Deployment & Environments) — same as every prior story.

### References

- [Source: epics.md Epic 1 / Story 1.4] — acceptance criteria origin (verbatim Given/When/Then, restructured into a numbered list here with two added explicit scope-boundary ACs, mirroring Stories 1.2/1.3's pattern).
- [Source: prd.md FR-1, FR-2] — Main List content requirements; Visibility Score inputs and the explicit `[ASSUMPTION]` authorizing this story to originate the weighting.
- [Source: addendum.md "Visible Aircraft Score — inputs"] — the only concrete (still weight-less) description of the scoring inputs and the worked example this story's Task 1 tests against.
- [Source: ARCHITECTURE-SPINE.md AD-4] — `VisibilityScore` takes `NormalizedAircraft` + observer state, pure, no I/O.
- [Source: ARCHITECTURE-SPINE.md AD-1] — `ui/` depends only on `app/`'s public state/API, never directly on `adapters/`/`ports/`; also the domain-must-not-depend-on-ports reasoning for Task 1's plain-`f64` signature.
- [Source: ARCHITECTURE-SPINE.md AD-2] — `app/` is sole writer of aircraft state; UI renders a read-only snapshot.
- [Source: ARCHITECTURE-SPINE.md Structural Seed] — `ui/main_list.rs` named explicitly as the intended file.
- [Source: EXPERIENCE.md State Patterns] — Loading/Live-refresh/Empty state treatments quoted verbatim in Task 3.
- [Source: EXPERIENCE.md Voice and Tone] — the flagged-`[ASSUMPTION]` empty-state copy, "No aircraft within {radius}."
- [Source: DESIGN.md `components.list-row`, colors/typography/spacing tokens] — row styling source of truth, already implemented in `src/ui/theme.rs`.
- [Source: mockups/key-main-list.html] — the only concrete visual precedent for row layout and the plain-text bearing style; also the source of the confidence-badge/route-mismatch ambiguity resolved by AC #7/#8.
- [Source: 1-3-fetch-live-aircraft-data-from-a-provider.md Completion Notes, deferred-work.md] — `AircraftStateManager`'s exact current shape, the mutex-poison deferral this story resolves, and the confirmed no-UI-handle gap.

### Previous Story Intelligence (from Story 1.3)

- `AircraftStateManager` (`src/app/mod.rs`) as of Story 1.3: `snapshot: Arc<Mutex<Vec<NormalizedAircraft>>>`, `new()`, `snapshot(&self) -> Vec<NormalizedAircraft>` (clones out, currently `.expect()`s on a poisoned lock), `start_polling<P: AircraftProvider + Send + 'static>(&self, provider, latitude, longitude, radius_km, refresh_interval_s)` (spawns its own thread + current-thread tokio runtime internally, not itself `async`).
- `NormalizedAircraft` (`src/domain/mod.rs`) fields as of Story 1.3: `icao_hex: String`, `callsign/registration/aircraft_type: Option<String>`, `manufacturer/operator/origin/destination/airline: Option<String>` (always `None`), `latitude/longitude: f64`, `altitude_ft/ground_speed_kt/vertical_speed_fpm/heading_deg: Option<f64>`, `squawk/category: Option<String>`, `data_timestamp: chrono::DateTime<chrono::Utc>`.
- `src/main.rs` as of Story 1.3: `load_config_or_default()` (has `.sanitized()` cross-field recovery from the 1.3 code review), `build_sources`, `resolve_and_log_location` (background thread, calls `start_aircraft_polling` chained after successful location resolution), `start_aircraft_polling` (the function whose local `manager` this story must stop discarding).
- `src/ui/mod.rs` as of Story 1.1: `FlightScopeApp { dark_mode: bool }`, `new(cc: &eframe::CreationContext<'_>) -> Self`, renders a top panel (title + theme toggle) and a central panel with a static "Flights Nearby" heading + hardcoded "No aircraft within radius." label — this story's Task 4 replaces the label with real content.
- Review-cycle lessons carried forward: don't add a dependency before something actually needs it (no `geo` crate for this story's trig); a "can't be unit-tested" seam (egui rendering here) should be isolated behind a plain, fully-testable function rather than left untested wholesale (`ranked_aircraft`).
- `cargo build` / `cargo test` (55/55) / `cargo clippy --all-targets` / `cargo fmt --check` all clean as of Story 1.3's last review pass. Keep it that way. **Note: Story 1.3's implementation is currently uncommitted in git** (working-tree changes only, per `git status`) — this story's `baseline_commit` will be captured from current `HEAD` regardless, which still points at Story 1.2's commit until 1.3 is committed.

### Git Intelligence Summary

- Recent commit style: `11674b6 Implement Story 1.2: location sourcing and detection radius` — imperative-mood single-line summary, multi-paragraph body (what → why → review-fixes-applied if any), `Co-Authored-By: Claude Sonnet 5 <noreply@anthropic.com>` trailer. Follow the same shape for this story's eventual commit.

## Dev Agent Record

### Agent Model Used

### Debug Log References

### Completion Notes List

### File List
