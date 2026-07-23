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
