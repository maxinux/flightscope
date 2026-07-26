---
baseline_commit: 61e329467e4ff56eed9468e49efa109f23bdb2b7
---

# Story 7.4: FIDS Rotating Single-Aircraft Board

Status: in-progress

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a user,
I want the FIDS tab to show one aircraft at a time, cycling through the top 5, instead of a static list,
so that it reads like an actual departures board — one flight's full details at a glance, not a cramped 5-row table.

## Acceptance Criteria

1. **Given** the user is on the FIDS tab, **when** it renders, **then** it shows exactly one aircraft's full board entry (callsign, hardware/type, manufacturer where resolved, distance, bearing, and route) at a time — no list of the other 4 rendered below or alongside it, replacing Story 6.2's static 5-row layout entirely.
2. **Given** more than one aircraft is in the current top-`FIDS_TOP_N` set, **when** roughly `FIDS_ROTATION_INTERVAL` (6 seconds) elapses since the last switch, **then** the displayed entry advances to the next aircraft in the ranked top-N list, wrapping back to the first after the last — rotation state (current index, last-switched timestamp) lives in `FlightScopeApp` (`ui/mod.rs`) as ephemeral UI-local state, not `app/`, since it's purely a presentation concern (the same "ui-local, not app-owned" precedent `main_list.rs`'s own `the_one_icao_hex` selection state already sets).
3. **Given** the top-N set's membership or order changes between rotations (an aircraft entered/left detection range, or the ranking reshuffled), **when** the rotation timer next fires or the view re-renders, **then** the current index clamps into the new list's bounds rather than panicking or showing a stale/out-of-range entry.
4. **Given** exactly one aircraft (or zero) is in the top-N set, **when** the FIDS tab renders, **then** rotation is a no-op (one aircraft: it just stays displayed; zero: the existing empty state renders, unchanged from Story 6.2).
5. **Given** egui is an immediate-mode UI with no built-in timer/animation ticking, **when** the FIDS tab is the active view, **then** the render call requests a repaint scheduled for the remaining time until the next rotation (`ctx.request_repaint_after`), so the display advances on its own without requiring user input to trigger a redraw — scoped to only while the FIDS tab is active, not a global always-on repaint timer for the whole app.

## Tasks / Subtasks

- [ ] Task 1: Add rotation-timing pure functions to `ui/fids.rs`, extend `fids_rows` to also pair resolved metadata (AC: #2, #3, #4)
  - [ ] Subtask 1.1: `pub(super) const FIDS_ROTATION_INTERVAL: std::time::Duration = std::time::Duration::from_secs(6);`.
  - [ ] Subtask 1.2: `pub(super) fn rotation_index_for_frame(current_index: usize, last_rotation: std::time::Instant, now: std::time::Instant, len: usize) -> (usize, std::time::Instant)` — pure function: if `len == 0`, return `(0, now)` (resets the clock so a later non-empty cycle starts a fresh full interval rather than inheriting a stale elapsed duration from before the gap); otherwise clamp `current_index` to `len - 1` (AC #3); if `now.duration_since(last_rotation) >= FIDS_ROTATION_INTERVAL`, advance to `(clamped_index + 1) % len` and return `now` as the new `last_rotation` (AC #2); otherwise return the clamped index unchanged with `last_rotation` unchanged. For `len == 1` this computes `(0 + 1) % 1 == 0` every time it "advances" — a correct no-op display-wise (AC #4's one-aircraft case) even though `last_rotation` still resets internally each interval; that's harmless, not a bug.
  - [ ] Subtask 1.3: Widen `ui/detail.rs`'s private `resolved_manufacturer` to `pub(super)` (same "widen visibility for cross-module reuse" precedent already applied twice in this project to `resolved_aircraft_type`/`resolved_route_text`) — needed for the board entry's "manufacturer where resolved" field (AC #1). `resolved_route_text` is already `pub(super)` (Story 7.3's own review patch) — reuse it here too instead of a third duplicate `domain::format_route` call site.
  - [ ] Subtask 1.4: Change `fids_rows`'s signature to also take `resolved_metadata: &std::collections::HashMap<String, crate::app::AircraftMetadata>` and return `Vec<(&RankedAircraft, Option<&Route>, Option<&AircraftMetadata>)>` (3-tuple; same `.take(app::FIDS_TOP_N)` bound as today — this story does not change the resolution scope, only what's displayed from the same already-resolved set).
  - [ ] Subtask 1.5: Tests: `rotation_index_for_frame` — advances to the next index once the interval has elapsed; stays put before the interval elapses; clamps an out-of-range `current_index` down when the list has shrunk since the last frame; `len == 0` resets to index 0 and resets `last_rotation` to `now`; `len == 1` computes the same index (0) every time. Update `fids_rows`'s existing 4 tests for the new 3-tuple shape (pass an empty `&HashMap::new()` for metadata where a test doesn't care about it), and add one confirming metadata is correctly paired alongside route for the same entry.

- [ ] Task 2: Add rotation state to `FlightScopeApp`; thread it (plus `ctx`/`resolved_metadata`) into the FIDS call site (AC: #2, #5)
  - [ ] Subtask 2.1: `FlightScopeApp` gains two new ephemeral UI-local fields (AD-2's "expanded panels"/ephemeral-state exemption, same precedent `current_view`/`selected_icao_hex` already set — no `app/` involvement): `fids_rotation_index: usize` (`0` in both `Default::default()` and `new()`) and `fids_last_rotation: std::time::Instant` (`std::time::Instant::now()` in both).
  - [ ] Subtask 2.2: In the `View::Fids` match arm's `fids::render(...)` call (`ui/mod.rs`), add: the already-computed `resolved_metadata` local (same paired-lock-block value Story 7.2/7.3 already feed to `detail::render`/`main_list::render` — no new plumbing needed beyond this one more argument), a cloned `egui::Context` (mirror the `let ctx = ui.ctx().clone();` the `View::MainList` arm already does — cheap, `Context` is `Arc`-backed), and `&mut self.fids_rotation_index`/`&mut self.fids_last_rotation`.
  - [ ] Subtask 2.3: No dedicated test beyond Task 1's pure-function tests — the mutable-state threading itself has no branching logic of its own worth a separate test (same reasoning `main_list::the_one`'s call-site threading wasn't separately tested beyond its own pure `the_one_icao_hex` function).

- [ ] Task 3: Replace the static 5-row layout with a single rotating board entry (AC: #1)
  - [ ] Subtask 3.1: `fids::render`'s signature gains `resolved_metadata: &std::collections::HashMap<String, AircraftMetadata>`, `ctx: &egui::Context`, `rotation_index: &mut usize`, `last_rotation: &mut std::time::Instant` (add `AircraftMetadata` to the existing `use crate::app::{...}` import list). Every other existing parameter (`dark_mode`, `aircraft_snapshot`, `observer_location`, `detection_radius_km`, `top_routes`, `dimmed`, `units`) is unchanged.
  - [ ] Subtask 3.2: Inside the existing `ranked.is_empty()` branch (unchanged Empty-state rendering, AC #4's zero-aircraft case), also reset `*rotation_index = 0;` and `*last_rotation = std::time::Instant::now();` before returning, so a later non-empty cycle starts its rotation timer fresh rather than picking up a stale elapsed duration accrued during the empty gap.
  - [ ] Subtask 3.3: Call the updated `fids_rows(&ranked, top_routes, resolved_metadata)` (3-tuple, up to `FIDS_TOP_N` entries). Compute `let now = std::time::Instant::now();`, call `rotation_index_for_frame(*rotation_index, *last_rotation, now, rows.len())`, write both returned values back into `*rotation_index`/`*last_rotation`, then render **only** `rows[*rotation_index]`. Delete the existing `for (entry, route) in fids_rows(...) { render_row(...); ui.add_space(...); }` loop entirely — there must be no list of the other entries rendered below or alongside it (AC #1).
  - [ ] Subtask 3.4: Call `ctx.request_repaint_after(FIDS_ROTATION_INTERVAL.saturating_sub(now.duration_since(*last_rotation)))` unconditionally on every render of this function (AC #5). This is not a global always-on repaint timer for the whole app — `fids::render` is only ever invoked while `ui/mod.rs`'s `match self.current_view` is in the `View::Fids` arm, so the scheduled repaint stops firing the moment the user switches away, satisfying AC #5's explicit scope disclaimer.
  - [ ] Subtask 3.5: Rename `render_row` to `render_board_entry` (it no longer renders one row of several, it's the single entry) and rework its layout to read as a departures-board entry, not a cramped row — no DESIGN.md token exists for this exact composition, same "no spec exists, this story originates it" situation `ui/detail.rs`'s own panel composition already documents. At minimum: callsign in `theme::font_id_data_lg()` (matching the Detail pane's own "big callsign" treatment, more prominent than the old row's `font_id_data()`); type + manufacturer together (via the reused `detail::resolved_aircraft_type`/`detail::resolved_manufacturer`, e.g. joined as `"{type} · {manufacturer}"`); distance + bearing (reusing the existing `main_list::format_distance`/`domain::compass_abbreviation` calls, unchanged from today); route (via the reused `detail::resolved_route_text`, still in `palette.accent_amber` — this view's existing headline-datum treatment, unchanged from Story 6.2's own precedent).
  - [ ] Subtask 3.6: Tests: extend the existing `render_does_not_panic_for_any_state` smoke test to also cover a populated-with-more-than-one-aircraft case exercising at least two different `rotation_index` values (e.g. 0 and 1) to prove `render_board_entry` doesn't panic regardless of which entry is currently selected, alongside the existing Pending/Failed/Empty/populated-with-and-without-route combinations (now also crossed with with-and-without-metadata) — same combinatorial-smoke-test shape the existing test already uses, extended for the new parameters and mutable rotation state.

- [ ] Task 4: Manual verification + full test/lint pass
  - [ ] Subtask 4.1: `cargo test` — full suite green, including every new/updated test from Tasks 1–3.
  - [ ] Subtask 4.2: `cargo fmt --check` and `cargo clippy --all-targets` clean.
  - [ ] Subtask 4.3: Manual verification against the live binary, following the same `XDG_CONFIG_HOME`/`XDG_CACHE_HOME`-under-scratchpad + manual-location `config.toml` + `RUST_LOG=debug` + `timeout N cargo run --bin flightscope` technique prior Epic 6/7 stories already document in full — run for at least 30s (long enough to span multiple `FIDS_ROTATION_INTERVAL` periods) confirming no panics with real data flowing. Explicitly disclose the same sandboxing limitation every prior story's manual-verification step already carries: the actual on-screen single-entry-vs-list-of-5 visual change and the 6-second rotation timing cannot be visually confirmed in this environment (no interactive display, no way to click the FIDS tab); what's verified instead is that the pure `rotation_index_for_frame` function behaves correctly (Task 1's unit tests) and that the full binary runs for an extended period without panicking — the same "data flow verified end-to-end, rendering itself covered by the panic-smoke-test" precedent Story 6.2's own Completion Notes already established for this exact view.

## Dev Notes

- **Read `src/ui/fids.rs` in full before starting** — it's short (~230 lines) and this story rewrites most of its rendering logic while keeping its Pending/Failed/Empty-state handling, imports of `main_list::render_loading_state`/`render_location_unavailable_state`/`render_empty_state`/`dimmed_ink_color`/`format_distance`, and its overall `render` → `fids_rows` → per-entry-render structure intact. Only the "loop over up to 5 entries" part becomes "pick exactly one entry, by rotation index."
- **Architecture invariants this story must follow** (from `_bmad-output/planning-artifacts/architecture/architecture-FlightScope-2026-07-21/ARCHITECTURE-SPINE.md`):
  - AD-1: `ui/` depends only on `app/`'s public API. `AircraftMetadata` reaches `fids.rs` via the existing `pub use crate::ports::AircraftMetadata;` re-export in `app/mod.rs` (Story 7.2) — add it to `fids.rs`'s `use crate::app::{...}` list, don't import from `ports/` directly.
  - AD-2: Rotation state (`fids_rotation_index`, `fids_last_rotation`) is ephemeral UI-local presentation state, explicitly **not** `app/`-owned — the same category `current_view`/`selected_icao_hex`/`settings_open` already occupy in `FlightScopeApp`. Do not add anything to `AircraftStateManager` for this story; `app/mod.rs` is not touched at all.
  - AD-6 is not implicated — this story adds no new port/error type, only reuses ports already built by Stories 6.1/7.1/7.2.
- **This story does not touch `src/app/mod.rs` at all.** Everything it needs (`top_routes`, `resolved_metadata`, the resolution scope itself) already exists and is already computed every poll cycle by prior stories. This is purely a `ui/`-layer change (`fids.rs`, `ui/mod.rs`, and the two small `detail.rs` visibility widenings).
- **Why rotation state lives in `FlightScopeApp`, not inside `fids.rs` itself as a `static`/thread-local**: `fids::render` is a plain function, not a struct with its own persistent state across frames — `FlightScopeApp` is the only thing that already persists across frames the way `current_view` does, and the story's own AC #2 explicitly names it as the home for this state.
- **Why `fids_rows` still returns a `Vec` (of up to 5) rather than being replaced with a single-entry lookup function**: the rotation index needs something to index *into* — `fids_rows`'s existing `.take(FIDS_TOP_N)` bound is exactly the ordered, capped list rotation cycles through. Building that Vec every frame (5 entries, cheap) and then picking one by index is simpler and less error-prone than trying to compute "the Nth-ranked entry" directly without materializing the intermediate list.
- **Reuse `detail::resolved_aircraft_type`/`resolved_manufacturer`/`resolved_route_text` — do not reimplement any of their fallback logic a third time.** All three already correctly filter empty-string live-feed values (a review patch from Stories 7.2/7.3) before falling back to resolved metadata. A fourth independent copy of this logic in `fids.rs` would be exactly the kind of duplication Story 7.3's own code review flagged and fixed once already this epic.
- **`request_repaint_after`'s argument must never go negative** — `Duration` has no negative representation, so use `saturating_sub` (not plain `-`) when computing the remaining time, exactly as specified in Subtask 3.4. A `now` that's already past `last_rotation + FIDS_ROTATION_INTERVAL` (e.g. the app was backgrounded/suspended) should request an immediate repaint (`Duration::ZERO`), not panic or wrap.
- **Testing standard**: `fids.rs`'s own established precedent (Story 6.2) already holds pure functions (`fids_rows`) to an exhaustive-unit-test bar while treating `render`/`render_row` (now `render_board_entry`) as an untestable-content, panic-smoke-tested-only seam (egui rendering can't be introspected for text content anywhere in this codebase). `rotation_index_for_frame` gets the same exhaustive pure-function treatment as `fids_rows` — do not fold its logic untested into `render` directly.

### Project Structure Notes

- Updated file: `src/ui/detail.rs` — `resolved_manufacturer` widened from private to `pub(super)` (no other change; `resolved_aircraft_type`/`resolved_route_text` are already `pub(super)` from Stories 7.2/7.3).
- Updated file: `src/ui/fids.rs` — new `FIDS_ROTATION_INTERVAL` const and `rotation_index_for_frame` pure function; `fids_rows` signature widened to a 3-tuple with metadata; `render`'s signature gains `resolved_metadata`/`ctx`/`rotation_index`/`last_rotation`; the per-entry loop replaced with a single rotation-indexed entry; `render_row` renamed to `render_board_entry` with a reworked, more prominent layout.
- Updated file: `src/ui/mod.rs` — `FlightScopeApp` gains `fids_rotation_index`/`fids_last_rotation` fields (`Default`/`new()` both updated); the `View::Fids` `fids::render(...)` call site gains four more arguments.
- No `src/app/mod.rs`, `src/main.rs`, or `Cargo.toml` changes.

### References

- [Source: src/ui/fids.rs] — the entire file this story substantially rewrites; read in full before starting.
- [Source: src/ui/detail.rs] — `resolved_aircraft_type`/`resolved_manufacturer`/`resolved_route_text`, the direct reuse targets (the first and third already `pub(super)`; this story widens the second the same way).
- [Source: src/ui/mod.rs] — `FlightScopeApp`'s existing ephemeral-state fields (`current_view`, `selected_icao_hex`) this story's two new fields mirror; the `View::Fids` match arm this story's call site lives in; the existing `let ctx = ui.ctx().clone();` pattern in the `View::MainList` arm.
- [Source: _bmad-output/planning-artifacts/architecture/architecture-FlightScope-2026-07-21/ARCHITECTURE-SPINE.md#AD-1, #AD-2, #AD-6] — governing architecture rules for this story.
- [Source: _bmad-output/planning-artifacts/epics.md#Epic-7] — this story's parent epic and AC source (the final story in Epic 7).
- [Source: _bmad-output/implementation-artifacts/6-2-fids-top-5-flight-board.md] — the story that originally built `fids.rs`; its live-verification technique and "data flow verified, rendering covered by panic-smoke-test" precedent this story's own Task 4 follows.

## Dev Agent Record

### Agent Model Used

### Debug Log References

### Completion Notes List

### File List
