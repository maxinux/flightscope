# Deferred Work

## Deferred from: code review of story-1-2-location-sourcing-detection-radius (2026-07-22)

- **GeoclueSource doesn't check latitude/longitude for NaN (only altitude does)** [src/adapters/location/geoclue.rs] — low practical risk when Geoclue does succeed; add `is_finite()` checks alongside altitude's if this ever bites.
- **No range validation ([-90,90]/[-180,180]) on gpsd-parsed or config-supplied coordinates** [src/adapters/location/gpsd.rs, src/config.rs] — no current consumer of these values before Story 1.4; revisit when Main List renders them, or when Epic 4's Settings UI adds input validation.
- **No write timeout on the gpsd socket write, only a read timeout** [src/adapters/location/gpsd.rs] — tiny fixed write (`?WATCH=...`), low practical blocking risk; add `set_write_timeout` if it ever matters.
- **gpsd `"class":"ERROR"` responses aren't fast-failed, fall through to MAX_LINES/timeout** [src/adapters/location/gpsd.rs] — latency-only cost, not a correctness issue.
- **D-Bus error-name matching uses `.contains()` rather than a more precise `.ends_with()`** [src/adapters/location/geoclue.rs] — negligible real risk given D-Bus's namespaced error names; tighten if a false-match ever actually occurs.
- **Geoclue's `Accuracy` D-Bus property is documented in Task 4 but never modeled in the proxy trait** [src/adapters/location/geoclue.rs] — `Location` struct has no accuracy field to populate; add both together if accuracy becomes relevant (e.g. for a confidence display).
- **`RADIUS_PRESETS_KM` is added but unused and untested (Epic 4 forward reference)** [src/config.rs] — trivial const array, low risk; verify against PRD's stated preset list when Epic 4's Settings UI actually consumes it.

## Deferred from: code review of story-1-3-fetch-live-aircraft-data-from-a-provider (2026-07-22)

- **No backoff on `ProviderError::RateLimited`** [src/app/mod.rs] — deferred, architecture's own Deferred section explicitly scopes "provider adapter rate-limit/backoff strategy per source" as each adapter's own future concern, not a structural invariant this story must solve.
- **`AircraftStateManager::start_polling` has no idempotency guard against being called twice** [src/app/mod.rs] — deferred, not reachable via any current call site (called exactly once); relevant only if a future Settings-driven restart (Epic 4) calls it again.
- **`AircraftProvider::fetch`'s `radius_km` parameter has no defensive validation at the trait boundary itself** [src/adapters/providers/adsb_exchange.rs] — deferred, not reachable today since the only caller already validates via config; relevant only if a future caller bypasses config validation.
- **No `JoinHandle` is retained and there's no shutdown path for the polling thread** [src/app/mod.rs] — deferred, already explicitly accepted as fine for this story's scope; relevant once a stop/restart mechanism is needed.

## Deferred from: code review of story-1-4-nearby-aircraft-list-ranked-by-visibility-score (2026-07-22)

- **`distance_score` divides by `detection_radius_km` with no guard for 0/negative values** [src/domain/mod.rs] — deferred, not reachable today since the only caller always passes `Config::load`-validated radius; same precedent as Story 1.3's identical `radius_km`-at-the-trait-boundary deferral.
- **`ranked_aircraft` recomputes `distance_km`/`bearing_deg` a second time inside `domain::visibility_score`, and clones each `NormalizedAircraft` again** [src/ui/main_list.rs] — deferred, bounded/negligible at this app's realistic scale.
- **`animate_value_with_time` state is never evicted for aircraft that leave the detection radius** [src/ui/main_list.rs] — deferred, unbounded but practically negligible growth for realistic session lengths.
- **Route rendering only handles `(Some, Some)` for origin/destination** [src/ui/main_list.rs] — deferred, currently unreachable since both fields are always `None` together (Story 1.3 scope boundary); relevant once a future story populates route data.

## Deferred from: code review of story-1-5-aircraft-detail-pane (2026-07-22)

- **`field_row`/`render_row` use plain `ui.horizontal(...)` with no wrapping/truncation for arbitrarily long values** [src/ui/detail.rs, src/ui/main_list.rs] — deferred, cosmetic, largely mitigated once the Detail panel's width-bound patch lands; not worth a wrapping mechanism at this app's realistic data-density.
- **`render_location_unavailable_state`'s message never surfaces the actual config file path**, though `config::default_config_path()` is already public and used elsewhere [src/ui/main_list.rs] — deferred, pre-existing Story 1.4 code (already through its own review pass) bundled into the Story 1.5 diff only because Story 1.4's implementation was never committed separately until now.

## Deferred from: code review of story-2-1-bearing-elevation-direction-assistance (2026-07-23)

- **No "glow" treatment for the top-ranked/selected aircraft** (DESIGN.md Elevation & Depth: "a subtle accent-colored glow ... rather than a shadow") [src/ui/direction_callout.rs, src/ui/main_list.rs] — deferred, this gap has silently existed since Story 1.4 (no list row ever got it either); egui has no built-in blur/glow primitive, so implementing it well is nontrivial custom painting, not proportionate to this story's data-plumbing scope.
- **Bearing numbers can display `"360°"` instead of `"0°"`** for bearings very close to the wrap boundary (e.g. `359.96°` rounds to `360` under `{:.0}` display formatting) [src/ui/main_list.rs, src/ui/detail.rs] — deferred, pre-existing Story 1.4/1.5 code; only the new `direction_callout.rs` instance of this same bug was in scope to fix in this review.

## Deferred from: code review of story-2-2-compass-view (2026-07-23)

- **Two aircraft sharing the exact same bearing/distance produce coincident Compass View markers**, and egui's hit-test tie-break always favors the last-iterated (lowest-ranked, since `ranked` is sorted descending) marker — the higher-ranked aircraft's marker becomes the one that's unclickable/unhoverable [src/ui/compass.rs] — deferred, needs a jitter/dedup mechanism disproportionate to how rarely two aircraft would sit at genuinely identical bearing and distance at this app's realistic scale.
- **The Compass View hover label (callsign + distance) has no offscreen/edge-of-pane clipping awareness** — a marker near the rose's edge can render its label clipped by or overlapping surrounding UI, since egui's painter isn't clipped to the rose's own rect by default [src/ui/compass.rs] — deferred, purely cosmetic; click/hover detection itself is unaffected.

## Deferred from: code review of story-3-2-prediction-confidence-mode (2026-07-23)

- **Main List rows now pack the new Confidence badge onto an already-unwrapped `ui.horizontal` row** (callsign/route + altitude + distance + bearing + badge) [src/ui/main_list.rs] — deferred, same pre-existing category as this file's own already-tracked wrapping/truncation entry above (Story 1.5's review); the badge's short label text ("HIGH"/"MEDIUM"/"LOW") is low-risk relative to the values already flagged there, not a new class of problem.

## Deferred from: code review of story-3-3-local-metadata-cache (2026-07-23)

- **`AircraftStateManager::start_polling` has grown a new parameter in each of the last three stories and is now at 8 arguments** (suppressed via `#[allow(clippy::too_many_arguments)]`) [src/app/mod.rs] — deferred, a `PollConfig`-style params-struct refactor is reasonable, but Stories 3.4/3.5 are both expected to add more parameters here per this project's own established growth pattern; better to shape the refactor once their actual needs are known than guess the right grouping now.

## Deferred from: code review of story-3-4-provider-failure-resilience (2026-07-23)

- **Repeated full cache re-read + re-prediction on every failed poll tick** [src/app/mod.rs, `start_polling`'s `Err` branch] — no short-circuit skips the `get_all_aircraft`/`to_predicted` work when the cache content hasn't changed since the last failed tick; wasted I/O/CPU during an outage, not a functional bug, negligible at this app's realistic single-observer cache size. Revisit alongside a future cache-age/TTL policy if one is added.
- **`status_banner` uses identical `accent_red` styling for both `Stale` and `Offline`** [src/ui/mod.rs] — no DESIGN.md token exists to guide a two-severity treatment, and this story's own AC #6 already disclosed finer-grained visual differentiation as out of scope; text alone currently distinguishes the two states.
- **No `FlightScopeApp::ui()`-level integration test wiring `data_source_status` end-to-end** [src/ui/mod.rs] — pre-existing testing-style limitation across this entire file (same for `aircraft_snapshot`/`observer_location`); every existing test exercises individual rendering functions directly, not the full `App::ui()` call.
- **AC #5's "banner renders above Detail panel/CentralPanel" spatial claim is structurally plausible but not empirically verified** [src/ui/mod.rs, `status_banner` call site] — already self-disclosed in the story's own Task 7 Completion Notes; the call order matches this file's own established `egui::Panel`/bare-widget composition idiom, but no automated or visual check confirms the rendered stacking order (no screenshot tooling was available in this review's sandbox either).

## Deferred from: code review of story-3-5-offline-degradation (2026-07-23)

- **Aircraft Detail's field label and value share the same `ink_secondary` color when dimmed** [src/ui/detail.rs, `field_row`] — `field_row`'s label is always `ink_secondary`; when `dimmed`, the value also becomes `ink_secondary` (AC #2 only specifies values swap `ink_primary`→`ink_secondary`, and doesn't address label/value contrast). Label and value text become visually indistinguishable exactly when the panel is showing stale/dropped data — a real legibility tradeoff, but it follows EXPERIENCE.md's literal token citation as written. Worth a future design pass (e.g. a distinct third tone for dimmed values).
