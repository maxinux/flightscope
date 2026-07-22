# Deferred Work

## Deferred from: code review of story-1-2-location-sourcing-detection-radius (2026-07-22)

- **GeoclueSource doesn't check latitude/longitude for NaN (only altitude does)** [src/adapters/location/geoclue.rs] — low practical risk when Geoclue does succeed; add `is_finite()` checks alongside altitude's if this ever bites.
- **No range validation ([-90,90]/[-180,180]) on gpsd-parsed or config-supplied coordinates** [src/adapters/location/gpsd.rs, src/config.rs] — no current consumer of these values before Story 1.4; revisit when Main List renders them, or when Epic 4's Settings UI adds input validation.
- **No write timeout on the gpsd socket write, only a read timeout** [src/adapters/location/gpsd.rs] — tiny fixed write (`?WATCH=...`), low practical blocking risk; add `set_write_timeout` if it ever matters.
- **gpsd `"class":"ERROR"` responses aren't fast-failed, fall through to MAX_LINES/timeout** [src/adapters/location/gpsd.rs] — latency-only cost, not a correctness issue.
- **D-Bus error-name matching uses `.contains()` rather than a more precise `.ends_with()`** [src/adapters/location/geoclue.rs] — negligible real risk given D-Bus's namespaced error names; tighten if a false-match ever actually occurs.
- **Geoclue's `Accuracy` D-Bus property is documented in Task 4 but never modeled in the proxy trait** [src/adapters/location/geoclue.rs] — `Location` struct has no accuracy field to populate; add both together if accuracy becomes relevant (e.g. for a confidence display).
- **`RADIUS_PRESETS_KM` is added but unused and untested (Epic 4 forward reference)** [src/config.rs] — trivial const array, low risk; verify against PRD's stated preset list when Epic 4's Settings UI actually consumes it.
