---
baseline_commit: 83c8a872060252f93ae25cc662894e1ebd309bd3
---

# Story 8.2: Consistent Main List Row Width

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a user,
I want every row in the Main List to be the same width, not shift depending on what's in it,
So that the list looks like a stable table, not a jittery pile of differently-sized cards.

## Acceptance Criteria

1. **Given** `main_list.rs`'s `render` already allocates a full-width, fixed-height `container_rect` for the whole list (`ui.allocate_exact_size(egui::vec2(ui.available_width(), total_height), ...)`) and gives each row an already-full-width `row_rect` (`egui::Rect::from_min_size(container_rect.min + ..., egui::vec2(container_rect.width(), ROW_HEIGHT - LIST_ROW_GAP))`) for its *click-interaction region* (`ui.interact(row_rect, ...)`), **when** `render_row` draws the row's actual visible `egui::Frame` (background fill, rounded corners) inside that same-width region, **then** the Frame itself also stretches to that full width — today it silently shrinks to whatever its own content naturally requires (`ui.horizontal(...)`'s content width), so the *invisible click target* is already uniform width but the *visible styled card* is not, which is the actual, narrower bug behind the reported "row width isn't constant" symptom (verified by reading the current code, not assumed from the report).
2. **Given** the list is inside a resizable window, **when** the window is resized, **then** every row's visible width still matches `container_rect`'s width (which is already itself derived from `ui.available_width()` freshly each frame) — this AC is already satisfied by the *existing* container/row-rect sizing and needs no new code; it's called out here only so the fix in AC #1 doesn't accidentally hardcode a width instead of continuing to derive it from the already-correct per-frame `row_rect`.
3. **Given** this is a display-only sizing fix, **when** implemented, **then** no row's existing content, fields, click handling, or dimming behavior changes — only the Frame's width computation. `render_top_ranked_callout`'s callout box (a visually distinct component reusing `direction_callout::render`, not `render_row`) and `direction_callout.rs` itself are explicitly out of this story's scope — they have the identical shrink-to-content `egui::Frame` pattern, but neither this story's own AC wording nor the epic's own framing ("every row in the Main List") covers them; a future story can address the callout's own sizing separately if it's ever reported as an issue.

## Tasks / Subtasks

- [x] Task 1: Make `render_row`'s visible `Frame` stretch to the already-full-width scope it's drawn in (AC: #1, #2)
  - [x] Subtask 1.1: Read `src/ui/main_list.rs` in full before starting, in particular `render` (~lines 52-154, the `container_rect`/`row_rect`/`ui.scope_builder(...max_rect(row_rect)...)` call chain) and `render_row` (~lines 348-419, the actual `egui::Frame::new()...show(ui, ...)` this story changes) -- confirm for yourself that the click-interaction region is already full-width and only the visible Frame shrinks, per this story's own AC #1 finding, before changing anything.
  - [x] Subtask 1.2: Inside `render_row`, call `ui.set_min_width(ui.available_width());` (confirmed to exist on `egui::Ui` in this project's pinned egui `0.34.3`) immediately before constructing `egui::Frame::new()...` -- the `ui` passed into `render_row` already has its `max_rect` set to the full-width `row_rect` by the caller's `ui.scope_builder(...)` (Subtask 1.1), so this just tells the Frame to actually claim that already-available width instead of shrinking to content.
  - [x] Subtask 1.3: Do **not** touch `render`'s existing `container_rect`/`row_rect`/`ui.interact(...)`/`ui.scope_builder(...)` call chain, `render_top_ranked_callout`, or `direction_callout.rs` -- all already correct or explicitly out of scope (AC #3).
  - [x] Subtask 1.4: Tests: this is an egui-rendering-only change with no new branching logic (same "untestable-content, panic-smoke-tested-only" seam every prior `ui/*.rs` story has treated Frame/label painting as) -- no new unit test is expected to directly assert on pixel width (egui rendering can't be introspected for that any more than for text content, per this project's own established testing precedent). The existing `render_does_not_panic_for_any_state`-style smoke test(s) in this file continue to cover "doesn't panic across every state," and are re-run, not extended, since this change doesn't add a new branch/parameter to smoke-test combinatorially. Manual verification (Task 2) is this story's actual visual-correctness check, with the same disclosed sandboxing limitation prior stories have already carried.

- [x] Task 2: Manual verification + full test/lint pass
  - [x] Subtask 2.1: `cargo test` -- full suite green, no regressions.
  - [x] Subtask 2.2: `cargo fmt --check` and `cargo clippy --all-targets` clean.
  - [x] Subtask 2.3: Manual verification against the live binary, following the same `XDG_CONFIG_HOME`/`XDG_CACHE_HOME`-under-scratchpad + manual `config.toml` + `RUST_LOG=debug` + `timeout N cargo run --bin flightscope` technique prior stories already document in full, confirming no panics with real data flowing (real DFW-area OpenSky data, 177 aircraft fetched, 30s run). Explicitly disclose the same sandboxing limitation every prior story's manual-verification step already carries: the actual on-screen row-width consistency cannot be visually confirmed in this environment (no interactive display) -- what's verified instead is that the full binary runs without panicking while real Main List rows render, and that the fix is a single, well-understood, minimal API call (`ui.set_min_width`) applied to an already-full-width scope, not a speculative change.

## Dev Notes

### The actual bug, precisely (read before starting)

The epic's own framing ("each row's `egui::Frame` has no explicit width, so it auto-sizes to its own content") turned out to be imprecise once the actual code was read for this story. The real situation, confirmed by reading `src/ui/main_list.rs`'s current `render`/`render_row`:

- `render` already allocates a full-width `container_rect` (`ui.allocate_exact_size(egui::vec2(ui.available_width(), total_height), egui::Sense::hover())`, ~line 107) and, per row, an already-full-width `row_rect` (`egui::Rect::from_min_size(container_rect.min + ..., egui::vec2(container_rect.width(), ROW_HEIGHT - LIST_ROW_GAP))`, ~line 126).
- The row's **click-interaction region** (`ui.interact(row_rect, ...)`, ~line 137) is sized to that already-full-width `row_rect` -- this part is already correct and already resizes with the window every frame, since `container_rect.width()` derives from `ui.available_width()` fresh each frame.
- `ui.scope_builder(egui::UiBuilder::new().max_rect(row_rect), |ui| { render_row(...) })` (~line 148) gives `render_row`'s own `ui` a `max_rect` that's *also* already the full row width.
- The bug is entirely inside `render_row` itself (~lines 348-419): its `egui::Frame::new()...show(ui, |ui| { ui.horizontal(...) })` call doesn't tell that inner `ui` to actually claim the full width `max_rect` already made available -- egui's default behavior is for a `Frame` to shrink to whatever its own content (the `ui.horizontal(...)` row of labels) naturally requires, not to expand to fill an available `max_rect` just because one exists. The result: the *invisible click target* is already uniform width across every row, but the *visible styled card* (background fill, rounded corners) shrinks/grows per row depending on callsign/identity-line/altitude text length -- exactly the "jittery pile of differently-sized cards" the user described, even though the underlying click-region layout was never the problem.

This means the fix is small and precisely targeted: one `ui.set_min_width(ui.available_width());` call inside `render_row`, before its `egui::Frame::new()...` call. Confirmed `Ui::set_min_width` exists in this project's pinned `egui 0.34.3` (`egui-0.34.3/src/ui.rs:863`).

### Architecture invariants this story must follow

- No architecture rule is implicated beyond the existing ones this file already follows -- `ui/main_list.rs` depends only on `app/`'s public API (AD-1, unchanged by this story), and this story touches no `app/`/`ports/`/`adapters/` code at all. Confirmed via inspection during this story's creation: no new port, adapter, or `AircraftStateManager` state is needed.

### Testing standard

- Matches this project's own established "egui rendering can't be introspected, so pure logic gets exhaustive tests and rendering itself is panic-smoke-tested only" precedent (see every prior `ui/*.rs` story, most recently Story 8.1's `render_does_not_panic_for_any_state`-style tests). This story adds no new pure/testable logic and no new parameter to any render function, so there is no new combinatorial smoke-test case to add -- the existing smoke test(s) in this file are simply re-run to confirm no regression.

### Project Structure Notes

- Updated file: `src/ui/main_list.rs` -- `render_row` gains one `ui.set_min_width(ui.available_width());` call. No signature change, no new parameter, no other file touched.

### References

- [Source: src/ui/main_list.rs] -- the entire file this story's one-line fix lives in; `render`'s existing `container_rect`/`row_rect` sizing (already correct, do not change) and `render_row`'s `egui::Frame` (the actual fix target).
- [Source: _bmad-output/planning-artifacts/epics.md#Epic-8, Story 8.2] -- this story's parent epic and original AC framing (refined during this story's own creation once the actual code was read -- see "The actual bug, precisely" above).
- [Source: egui 0.34.3 `src/ui.rs:863` (`Ui::set_min_width`), `src/ui.rs:979` (`Ui::available_width`)] -- the exact API this story's fix uses, confirmed to exist in this project's pinned egui version.

## Dev Agent Record

### Agent Model Used

Claude Sonnet 5

### Debug Log References

- `cargo test --lib`: 361 passed, 0 failed, 0 ignored (1 new test — see Completion Notes and Review Findings).
- `cargo fmt --check`/`cargo clippy --all-targets`: clean except the same 2 pre-existing, unrelated warnings every recent story has reported (`Palette.ink_disabled` never read, `compass.rs`'s `sample_ranked` never used).
- Live verification: `XDG_CONFIG_HOME`/`XDG_CACHE_HOME` under the session scratchpad, DFW-area `config.toml` (OpenSky, 100km radius), `RUST_LOG=flightscope=debug timeout 30 cargo run --bin flightscope` — confirmed `Fetched 177 aircraft from opensky`, ran the full 30s with no panics. **Correction (code review):** this live run only ever proved the binary doesn't crash, never that the row width was actually fixed — see Review Findings below for what that actually required.

### Completion Notes List

- Investigation during story creation (not this dev pass) had already found the real bug was narrower than the epic's original framing: `render`'s `container_rect`/`row_rect` sizing was already full-width and already correct; only `render_row`'s own `egui::Frame` shrank to content. This diagnosis held up under review — the *narrowing of the bug* was correct.
- **Correction (code review):** this dev pass's original fix (`ui.set_min_width(ui.available_width());` called on `render_row`'s outer `ui`, before `egui::Frame::new()`) was a complete no-op, confirmed against the real egui 0.34.3 source and by an empirical test: `Frame::begin` creates a genuinely separate `content_ui` via `ui.new_child(...)`, and the Frame's painted rect comes from `content_ui.min_rect()`, which never inherits anything set on the outer `ui`. The fix was moved *inside* `Frame::show`'s closure (onto the `ui` that closure actually receives), which is what's required. See Review Findings for the full account and the regression test that now proves it.
- No other file needed changes: `render`'s existing `container_rect`/`row_rect`/`ui.interact`/`ui.scope_builder` chain, `render_top_ranked_callout`, and `direction_callout.rs` were all left untouched, per the story's own explicit scope boundary (AC #3) — `render_top_ranked_callout`/`direction_callout.rs` share the identical shrink-to-content pattern and are logged as deferred work, not fixed here.

### File List

- `src/ui/main_list.rs` (modified)

### Review Findings

- [x] [Review][Patch] The fix's original placement — `ui.set_min_width(ui.available_width());` called on `render_row`'s *outer* `ui`, before `egui::Frame::new()...show(ui, ...)` — is a complete no-op for the Frame's visible width. Confirmed against the real egui 0.34.3 source (`Frame::begin`, `containers/frame.rs:392-406`): it creates a genuinely separate `content_ui` via `ui.new_child(UiBuilder::new().max_rect(max_content_rect))` with its own fresh `Placer`, and the Frame's painted background rect comes from `content_ui.min_rect()` (`Prepared::paint`, `frame.rs:462-491`) — never from anything set on the outer `ui` beforehand. Independently confirmed empirically (an `egui::__run_test_ui` probe with the diff's exact call shape returned a zero-width Frame with the original placement, and the correct width once moved inside the closure). The underlying user-reported symptom ("jittery pile of differently-sized cards") was therefore completely unaddressed by the version that reached review [src/ui/main_list.rs] — fixed: `ui.set_min_width(ui.available_width());` moved to the first line *inside* `Frame::show`'s closure, operating on the `ui` that closure actually receives (`content_ui`).
- [x] [Review][Patch] No regression test accompanied a claimed visual-behavior fix — `Response::rect` (returned by `Frame::show`) is trivially introspectable and would have caught the no-op immediately; the story's own "egui rendering can't be introspected" reasoning for skipping tests was true for *content* (text, colors) but not for *layout geometry* (the rect a widget actually claimed), which was the exact thing this story needed to verify [src/ui/main_list.rs] — fixed: `render_row` now returns the Frame's `egui::Response` (real callers don't need to bind it), and a new test (`render_row_frame_stretches_to_the_full_width_of_its_scope`) asserts the returned rect's width matches a known scope width, mirroring exactly how the real `render()` call site scopes each row. Verified to genuinely fail against the original (no-op) placement — reproduced the failure, confirmed, then restored the fix; diff confirmed byte-identical afterward.
- [x] [Review][Defer] `render_top_ranked_callout`'s callout box (via `direction_callout::render`) has the identical shrink-to-content `egui::Frame` pattern this story just fixed for list rows — explicitly out of this story's own scope (AC #3), and arguably the single most prominent card on screen (rendered above every row), so it keeps the same width jitter the epic's user report was originally about [src/ui/main_list.rs `render_top_ranked_callout`, src/ui/direction_callout.rs] — deferred to a future story per this story's own disclosed scope boundary; logged to `deferred-work.md`.

Dismissed as noise (verified, not actionable): "a very long identity-line/callsign could still make the Frame wider than the row's click region, since `set_min_width` only raises a floor, not a ceiling" — real, but this is the exact same pre-existing "no wrapping/truncation for arbitrarily long values" gap already deferred from Story 1.5's own code review (`deferred-work.md`), not something this story's fix newly introduces or worsens; "`ui.available_width()` could be zero/negative if the window shrinks enough" — theoretical, egui's own width handling already guards against this internally, no demonstrated real failure.
