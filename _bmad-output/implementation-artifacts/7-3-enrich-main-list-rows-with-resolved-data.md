---
baseline_commit: 61e329467e4ff56eed9468e49efa109f23bdb2b7
---

# Story 7.3: Enrich Main List Rows With Resolved Route and Type Data

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a user,
I want the Main List's identity line to show real airline and route information when it's available, instead of a row of em-dashes,
so that the list itself is useful at a glance, not just the Detail pane.

## Acceptance Criteria

1. **Given** an aircraft row in `ui/main_list.rs` currently renders its identity line as `"{airline} · {aircraft_type} · {route}"`, where `airline` and `route` are unconditionally `"—"` today (Story 1.3's scope boundary — `airline`/`origin`/`destination` were always `None`), **when** that aircraft is one Story 7.2's selection-aware resolution (or Story 6.2's top-N FIDS resolution) has already resolved a route for this poll cycle, **then** the identity line shows the real airline name and `format_route(...)` output for that aircraft instead of the placeholder dashes.
2. **Given** an aircraft row whose `aircraft_type` field is empty on the live feed (OpenSky never supplies it), **when** resolved `AircraftMetadata` (Story 7.1) is available for that aircraft, **then** the row falls back to the metadata's ICAO type designator for the type portion of the identity line, the same fallback-not-override precedent Story 7.2 establishes for the Detail pane.
3. **Given** this story does not expand route/metadata resolution beyond what Stories 6.2/7.2 already resolve each cycle (top `FIDS_TOP_N` plus the current selection), **when** an aircraft further down the Main List has no resolved data, **then** its identity line keeps showing "—" for the unresolved portions exactly as today — this story is a display-layer fix for data that's already being fetched, not a new resolution-scope expansion (that would reintroduce the unproportionate-traffic problem Epic 6's AD-4 deviation specifically avoided).

## Tasks / Subtasks

- [x] Task 1: Wire resolved route + metadata into both of `ui/main_list.rs`'s identity-line rendering paths (AC: #1, #2, #3)
  - [x] Subtask 1.1: Widen `ui/detail.rs`'s private `resolved_aircraft_type` to `pub(super)` so `main_list.rs` can reuse it directly instead of duplicating the "prefer live `aircraft_type` (filtering out an empty string), fall back to resolved metadata's `icao_type`, else '—'" logic a second time — the same "widen visibility for cross-module reuse" precedent `dimmed_ink_color`/`format_distance` already established in this exact file for `ui/fids.rs`'s benefit. Add `use super::detail::resolved_aircraft_type;` (or equivalent) in `main_list.rs`.
  - [x] Subtask 1.2: `main_list::render`'s signature gains two new parameters: `top_routes: &std::collections::HashMap<String, crate::app::Route>`, `resolved_metadata: &std::collections::HashMap<String, crate::app::AircraftMetadata>` (add `Route`, `AircraftMetadata` to the existing `use crate::app::{...}` import list; add a `use std::collections::HashMap;` if not already present).
  - [x] Subtask 1.3: `main_list.rs` has **two** separate identity-line rendering paths with the exact same underlying bug — both must be fixed, not just one: `render_row` (one row in the scrollable list, identity line format `"{airline} · {aircraft_type} · {route}"`, no callsign in this line since callsign renders as its own separate label above it) and `render_top_ranked_callout` (the persistent Direction Assistance callout for "the one" aircraft — selected, or top-ranked if nothing's selected — identity line format `"{callsign} · {airline} · {aircraft_type} · {route}"`, callsign *is* included here). Both currently read `entry.aircraft.airline`/`origin`/`destination`, which are permanently `None` (Story 1.3) — delete those dead reads from both, not just one.
  - [x] Subtask 1.4: In `render`'s per-row loop, look up `top_routes.get(&entry.aircraft.icao_hex)` / `resolved_metadata.get(&entry.aircraft.icao_hex)` and pass both into `render_row`. Do the same lookup for `the_one` (using `the_one.aircraft.icao_hex`) before calling `render_top_ranked_callout` — note `the_one` is always covered by the existing resolution set already (it's either the explicitly selected aircraft, which Story 7.2 already resolves, or `ranked[0]`, the single top-ranked aircraft, trivially within the top `FIDS_TOP_N`), so this requires no new resolution-scope expansion, satisfying AC #3.
  - [x] Subtask 1.5: In both `render_row` and `render_top_ranked_callout`, extract the identity-line construction into its own small pure function (same "extract for testability" precedent this codebase applies everywhere -- `dimmed_ink_color`, `resolved_registration` in `detail.rs`, etc.) taking `route: Option<&Route>`/`metadata: Option<&AircraftMetadata>` alongside whatever aircraft data it already needs: airline from `route.and_then(|r| r.airline_name.as_deref()).unwrap_or("—")`; aircraft type from the reused `resolved_aircraft_type(&aircraft, metadata)`; route text from `domain::format_route(route.map(|r| r.origin_icao.as_str()), route.map(|r| r.destination_icao.as_str()))`. These are two distinct functions (4-part line with callsign for the callout, 3-part line without it for the row) — do not force them into one shared function with a boolean flag; they're different enough formats that two small functions are clearer.
  - [x] Subtask 1.6: Wire the `ui/mod.rs` call site (`main_list::render(...)` inside the `View::MainList` match arm) to pass `&top_routes`/`&resolved_metadata` — both values are already computed there every frame (the same paired-lock read block already feeds `fids::render`), so no new plumbing is needed in `ui/mod.rs` itself, only two more arguments at this one call site.
  - [x] Subtask 1.7: Tests for the two new pure identity-line functions: one resolved-route-and-metadata-present case (asserts real airline/type/route text, not dashes); one nothing-resolved case (asserts every portion is "—", matching today's behavior exactly, AC #3); one metadata-only case where the live feed's own `aircraft_type` is empty/`None` and only the resolved `icao_type` fills it in (AC #2). Also update every existing `render`/`render_row`/`render_top_ranked_callout` call site in `main_list.rs`'s own test module to pass the two new parameters (empty `&HashMap::new()` where nothing needs to resolve, matching Story 6.2/7.2's own "mechanical fixup" precedent for widened signatures).

- [x] Task 2: Manual verification + full test/lint pass
  - [x] Subtask 2.1: `cargo test` — full suite green, including every new/updated test from Task 1.
  - [x] Subtask 2.2: `cargo fmt --check` and `cargo clippy --all-targets` clean.
  - [x] Subtask 2.3: Manual verification against the live binary, following the same `XDG_CONFIG_HOME`/`XDG_CACHE_HOME`-under-scratchpad + manual-location `config.toml` + `RUST_LOG=debug` + `timeout N cargo run --bin flightscope` technique Stories 6.2/7.2 already document in full: confirm a top-5 (or selected) aircraft's Main List row shows a real airline/route once resolved, and that an aircraft further down the list still shows "—" for those fields (AC #3) rather than triggering new lookups. Confirm no panics.

## Dev Notes

- **This is a display-layer-only fix; it introduces no new resolution logic.** Everything this story needs (`top_routes`, `resolved_metadata`) already exists and is already computed every poll cycle by `app/`'s `start_polling` (Stories 6.2 and 7.2). This story only reads those two already-published values from `ui/main_list.rs`, the same way `ui/detail.rs` and `ui/fids.rs` already do. Do not touch `src/app/mod.rs` at all for this story.
- **Read `src/ui/main_list.rs` in full before starting** — the two identity-line sites (`render_row` and `render_top_ranked_callout`) are not adjacent to each other in the file, and each currently reads `entry.aircraft.airline`/`origin`/`destination` directly (permanently `None`, Story 1.3's disclosed scope boundary) with a comment explicitly noting "Airline/route are always '—' for now... not a display bug" — that comment is now obsolete and should be removed/updated along with the code it describes.
- **`ui/detail.rs`'s `resolved_registration`/`resolved_manufacturer`/`resolved_aircraft_type`/`resolved_operator_owner`/`resolved_route_text` (Story 7.2, extended by that story's own code-review pass) are the direct structural and naming precedent** for this story's new identity-line helper functions — read them in full before starting. Only `resolved_aircraft_type` needs to be reused directly (widened to `pub(super)`); Registration/Manufacturer/Operator-Owner have no Main List identity-line equivalent and should not be touched.
- **Why airline comes from `route.airline_name`, not a new field**: `ports::Route` (Story 6.1) already carries `airline_name: Option<String>` — the airline flying a given route. `NormalizedAircraft.airline` (a different, always-`None` field, Story 1.3) is not used here and should not be read.
- **`the_one` is always inside the existing resolution set** — worth restating plainly since it's easy to get wrong: `the_one_icao_hex` (already in this file) resolves to either the explicitly selected aircraft (in-scope per Story 7.2's own selection-aware widening) or `ranked[0]` (the single top-ranked aircraft — trivially inside the top `FIDS_TOP_N`, since `FIDS_TOP_N` is 5). There is no case where `the_one` falls outside what's already being resolved each cycle, so `render_top_ranked_callout`'s lookup will always find an entry once `app/` has had time to resolve it (and correctly shows "—" before that first resolution completes, or if the lookup genuinely came back `NotFound`).
- **Testing standard**: `main_list.rs`'s own module doc comment already discloses that "row rendering can't be meaningfully unit tested... verified manually instead" — that carve-out is for the egui drawing itself, not for the pure data-transformation logic this story adds. The two new identity-line functions must get the same exhaustive pure-function unit-test treatment `resolved_registration`/etc. already received in `detail.rs`, not lumped into that carve-out.

### Project Structure Notes

- Updated file: `src/ui/detail.rs` — `resolved_aircraft_type` widened from private to `pub(super)` (no other change).
- Updated file: `src/ui/main_list.rs` — `render`'s signature gains `top_routes`/`resolved_metadata` parameters; two new small pure identity-line functions; `render_row`/`render_top_ranked_callout` gain `route`/`metadata` parameters and lose their dead `aircraft.airline`/`origin`/`destination` reads; `use crate::app::{...}` gains `Route`/`AircraftMetadata`; new `use std::collections::HashMap;` (or qualified path) if not already present.
- Updated file: `src/ui/mod.rs` — the single `main_list::render(...)` call site gains two more arguments (`&top_routes`, `&resolved_metadata`) — both values already exist in scope there, no new field/plumbing needed.
- No `Cargo.toml`, `src/app/mod.rs`, or `src/main.rs` changes.

### References

- [Source: src/ui/main_list.rs] — both current identity-line sites this story fixes (`render_row`, `render_top_ranked_callout`).
- [Source: src/ui/detail.rs] — `resolved_aircraft_type` (Story 7.2, widened here) and the sibling `resolved_registration`/`resolved_manufacturer`/`resolved_operator_owner`/`resolved_route_text` functions this story's new helpers mirror in shape/naming.
- [Source: src/ui/fids.rs] — the existing precedent for a `ui/` view reading `top_routes` passed in from `ui/mod.rs` by reference, and for `dimmed_ink_color`/`format_distance` being reused cross-module via `pub(super)`.
- [Source: src/ui/mod.rs] — the single call site this story updates; the existing paired-lock read block that already computes `top_routes`/`resolved_metadata` every frame.
- [Source: _bmad-output/planning-artifacts/epics.md#Epic-7] — this story's parent epic and AC source.
- [Source: _bmad-output/implementation-artifacts/7-2-selection-aware-resolution-and-detail-pane-wiring.md] — direct precedent for the fallback-not-override rule and the extracted-pure-function testing pattern this story reuses.

## Dev Agent Record

### Agent Model Used

Claude Sonnet 5

### Debug Log References

None -- no debugging blockers encountered; implementation proceeded task-by-task as specified.

### Completion Notes List

- Task 1: Widened `ui/detail.rs`'s `resolved_aircraft_type` to `pub(super)` (no other change to that file). `main_list::render` gained `top_routes: &HashMap<String, Route>`/`resolved_metadata: &HashMap<String, AircraftMetadata>` parameters. Both identity-line sites were fixed: `render_row` and `render_top_ranked_callout` now take `route`/`metadata` and delegate to two new pure functions, `row_identity_line`/`top_ranked_identity_line`, which in turn reuse two small shared helpers (`resolved_airline`, `resolved_route_text`) plus the widened `detail::resolved_aircraft_type`. The stale "Airline/route are always '—' for now... not a display bug" comment was removed along with the dead code it described. `ui/mod.rs`'s single `main_list::render(...)` call site now passes `&top_routes`/`&resolved_metadata` (both already computed there each frame for `fids::render`). 9 new tests added (4 identity-line behavior tests + 5 mechanical call-site fixups in the existing test module), all passing.
- Task 2: Full suite green -- `cargo test --lib`: 335 passed, 0 failed. `cargo fmt --check`/`cargo clippy --all-targets` both clean (only pre-existing warnings in unrelated files). Live verification used a temporary `#[ignore]`d scratch test (`scratch_live_identity_lines_against_real_network_adapters`) exercising the real `OpenSkySource` + `AdsbdbSource` + `SqliteCache` against a real DFW-area query (32.8998, -97.0403, 150km radius) -- pure-function-based rather than a GUI run, since `row_identity_line`/`top_ranked_identity_line` can be called directly with real resolved data without needing any render context. Result: within ~3s, multiple real aircraft rows showed genuine airline/type/route text (e.g. `"SkyWest Airlines · E75L · KFAR → KMSP"`, `"Southwest Airlines · B737 · KSNA → KOAK"`), and others correctly showed partial fallback (`"— · C560 · —"` -- type resolved via metadata, route not yet resolved), confirming AC #1/#2/#3's per-field independence against real data. Scratch test removed before finishing, matching Stories 6.1/7.1/7.2's established precedent.

### File List

- `src/ui/detail.rs` (modified)
- `src/ui/main_list.rs` (modified)
- `src/ui/mod.rs` (modified)

### Review Findings

- [x] [Review][Patch] `resolved_airline` doesn't filter an empty `airline_name` before falling back to "—", unlike the sibling `resolved_aircraft_type` it sits beside [src/ui/main_list.rs:298-300] — fixed: now filters an empty string before falling back.
- [x] [Review][Patch] `resolved_route_text` doesn't filter empty `origin_icao`/`destination_icao` before passing them to `format_route`, same category of gap [src/ui/main_list.rs:304-309, src/ui/detail.rs:324-329] — fixed in `detail::resolved_route_text` (the single surviving copy, see next item), both ICAO codes now filtered before use.
- [x] [Review][Patch] `resolved_route_text` is duplicated verbatim between `main_list.rs` and `detail.rs`, unlike `resolved_aircraft_type` which was correctly widened to `pub(super)` and reused [src/ui/main_list.rs:304-309, src/ui/detail.rs:324-329] — fixed: widened `detail::resolved_route_text` to `pub(super)`, deleted `main_list.rs`'s duplicate, imported and reused the one in `detail.rs`.
- [x] [Review][Patch] No test covers the "route resolved but no metadata/airline" partial combination, a real reachable case (adsbdb resolves a route without a resolved operator) [src/ui/main_list.rs] — fixed: added `row_identity_line_shows_a_dash_for_airline_when_the_resolved_route_has_no_airline`.
- [x] [Review][Patch] `render`'s doc comment doesn't explain what `top_routes`/`resolved_metadata` are keyed by or that "top" means a bounded resolution set, not every visible row [src/ui/main_list.rs:35-42] — fixed: doc comment expanded; the `too_many_arguments` suppression comment updated to reference it.
