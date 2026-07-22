---
baseline_commit: 59a3b099489a325e2ea93d0511d4ae6a868196bc
---

# Story 1.2: Location Sourcing & Detection Radius

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a user,
I want FlightScope to determine my location automatically (or fall back sensibly) and respect a configured detection radius,
so that the app knows where to look without requiring GPS hardware.

## Acceptance Criteria

1. Given the app starts with no location override configured, it attempts location sourcing in priority order — user-entered coordinates (config) → Geoclue → GPSD (FR4) — via adapters implementing the `LocationSource` port, with `app/` owning all fallback decisions (architecture AD-2).
2. Given a higher-priority source is unavailable (not configured, D-Bus/service unreachable, permission denied), the system falls back to the next source in the chain, without requiring an app restart.
3. Given all three sources fail to resolve a location, the system surfaces a clear "no location resolved" outcome (a typed error) rather than hanging, panicking, or silently defaulting to bogus coordinates.
4. Given a Detection Radius (5/10/25/50/100/200 km presets or a custom value) and observer altitude are present in the TOML config, they are correctly parsed into the app's typed `Config` struct at startup (FR5). Consumption by the aircraft query is Story 1.4's concern, not this story's — this AC only covers correct parsing/availability.
5. **Explicit scope boundary (not a silent gap):** FR4's 4th fallback, an interactive "manual pin on a map," is deferred until Map View exists (FR15, v0.2+ per PRD §8.2). Manual coordinate entry via the TOML config already satisfies FR4's priority-1 "user-entered coordinates" in the meantime — there is no 4th adapter in this story.

## Tasks / Subtasks

- [x] Task 1: Add `Config` with location/radius/altitude fields, parsed once from TOML (AC: #4)
  - [x] Add `serde` (with `derive` feature) and `toml` to `Cargo.toml` — architecture pins `toml` at `1.1.x`; verify the current published version on crates.io before pinning an exact one (`serde` was removed in Story 1.1's review as unused; re-adding it here is expected, not a regression — this is the story that actually needs it)
  - [x] In `src/config.rs`: define `Config { location: Option<ManualLocation>, detection_radius_km: f64, observer_altitude_m: Option<f64> }` and `ManualLocation { latitude: f64, longitude: f64 }`, both `#[derive(serde::Deserialize)]`
  - [x] Add a `Config::load(path: &Path) -> Result<Config, ConfigError>` that reads the TOML file once (AD-7 — no component re-reads the raw file after startup); a missing file is not an error, it's "use defaults" (no manual location override, a reasonable default radius — pick one from the preset list, e.g. 50km, and document the choice inline since PRD doesn't specify a default)
  - [x] `ConfigError` is its own small enum, same discipline as `LocationError` below — don't leave its shape to be invented ad hoc: `pub enum ConfigError { Io(std::io::Error), Parse(toml::de::Error), InvalidRadius(f64) }`
  - [x] `detection_radius_km` validation: reject zero/negative on load (`ConfigError::InvalidRadius`, not a panic) — PRD's presets (5-200km) imply a sane positive range, but don't hardcode the presets as the *only* legal values, since FR5 explicitly allows "a custom value" too
  - [x] `Config`, `ManualLocation` (and `Location`/`LocationError` in Task 2) should derive `Debug` at minimum — tests and later stories will want to assert/print them. Add `Clone` where it's obviously convenient (e.g. `Config` if it ends up held by more than one owner); don't force it onto types that don't need it
  - [x] **Config file path** (not specified anywhere upstream — this story's own decision, so it's made explicit here rather than left for the dev agent to invent): resolve via `$XDG_CONFIG_HOME/flightscope/config.toml`, falling back to `$HOME/.config/flightscope/config.toml` if `XDG_CONFIG_HOME` isn't set. Compute this with `std::env::var` only — do **not** add a `dirs`/`directories` crate for this, it's one `if`/`else` and pulling in a dependency for it would repeat the "don't add things before they're needed" lesson from Story 1.1's review. Do not create the directory or file if missing — Task 1's existing "missing file → defaults" behavior already covers a first-run machine correctly. Put this path-resolution as a small `fn default_config_path() -> PathBuf` next to `Config::load` in `src/config.rs`
- [x] Task 2: Define the `LocationSource` port and `Location`/`LocationError` types (AC: #1, #2, #3)
  - [x] In `src/ports/mod.rs`: `pub trait LocationSource { fn name(&self) -> &'static str; fn fetch(&self) -> Result<Location, LocationError>; }` — synchronous/blocking, not async (see Dev Notes on why tokio isn't introduced in this story)
  - [x] `pub struct Location { pub latitude: f64, pub longitude: f64, pub altitude_m: Option<f64> }`
  - [x] `pub enum LocationError { NotConfigured, Unavailable, PermissionDenied, Other(String) }` — this is `LocationSource`'s **own** dedicated error type, not `ProviderError` or `CacheError` reused. Architecture AD-6 fixed exactly this mistake for `Cache` (conflating error types across unrelated ports); don't reintroduce it here for `LocationSource`
- [x] Task 3: Implement `ManualSource` — the "user-entered coordinates" adapter (AC: #1 priority 1, #3)
  - [x] `src/adapters/location/manual.rs`: reads `Config.location`; `Some(loc)` → `Ok(Location)`, `None` → `Err(LocationError::NotConfigured)` (not `Unavailable` — this distinguishes "user hasn't set it" from "the source tried and failed," useful for later UI messaging even though no UI consumes it yet)
- [x] Task 4: Implement `GeoclueSource` — the Geoclue2 D-Bus adapter (AC: #1 priority 2, #2, #3)
  - [x] Add `zbus` to `Cargo.toml` — architecture pins `5.x` (confirmed current: `5.18.0`). Use default features but do **not** enable/add any tokio integration feature — this story stays on zbus's blocking API (next bullet) specifically so `tokio` isn't pulled in yet (that's Story 1.3, per AD-5). Check zbus 5.18.x's current docs for whether its blocking API needs any non-default feature flag enabled and note the actual flag name used in Completion Notes
  - [x] `src/adapters/location/geoclue.rs`: hand-written `zbus` proxy traits (via `#[zbus::proxy(...)]`) for the three Geoclue2 D-Bus interfaces — **do not use the `geoclue-zbus` crate** (architecture AD-3/Stack: it's abandoned, confirmed dormant since Jan 2022). Exact interface shape (verified against the freedesktop.org Geoclue Reference Manual for this story):
    - `org.freedesktop.GeoClue2.Manager` at fixed path `/org/freedesktop/GeoClue2/Manager`, service `org.freedesktop.GeoClue2`: method `GetClient() -> ObjectPath`
    - `org.freedesktop.GeoClue2.Client` at the **dynamic path returned by `GetClient()`** — do not hardcode this path: `Start()`, `Stop()` methods; `DesktopId: String` property (set before `Start()` — Geoclue's polkit consent prompt uses this to identify the requesting app; use `"flightscope"`); `Location: ObjectPath` property (path to the current Location object, valid after `Start()`)
    - `org.freedesktop.GeoClue2.Location` at the path from `Client.Location`: properties `Latitude: f64`, `Longitude: f64`, `Accuracy: f64` (meters), `Altitude: f64` (may be unavailable, i.e. NaN or absent depending on Geoclue's backend — handle as `Option`)
  - [x] Use `zbus`'s **blocking** proxy API (`#[zbus::proxy(..., blocking_name = "...")]` or equivalent — check the exact attribute against zbus 5.18.x's current docs, this project's earlier architecture research confirmed zbus 5.18.0 is current) so this story does not need to introduce `tokio` — that's Story 1.3's job (AD-5's async refresh loop applies to aircraft-provider polling, not this one-shot location fetch)
  - [x] Map D-Bus/zbus connection failures, method-call errors, and a denied polkit consent prompt to `LocationError::Unavailable` or `PermissionDenied` as appropriate — do not let a `zbus::Error` leak past this adapter's boundary (AD-1: adapters translate to the port's own error type)
  - [x] **Cannot be meaningfully unit-tested** without a live D-Bus session bus + running `geoclue` daemon — neither is installed on this dev machine (verified: no `geoclue`/`gpsd` binaries, no matching systemd units). Do not attempt to mock D-Bus for this story; keep the D-Bus I/O isolated in this one file so the fallback *logic* (Task 6) stays testable without it. Manual verification against a real Geoclue install is optional/environment-dependent, not a completion blocker (see Dev Notes)
- [x] Task 5: Implement `GpsdSource` — the GPSD adapter (AC: #1 priority 3, #2, #3)
  - [x] `src/adapters/location/gpsd.rs`: **hand-roll a minimal client against gpsd's plain-JSON wire protocol** — this project's own research for this story checked every published gpsd Rust crate on crates.io and found none clears the maintenance bar this project now insists on after the earlier `geoclue-zbus` incident (candidates were either stale, had zero verifiable adoption, or required C bindings). Protocol, confirmed against gpsd's own `gpsd_json(5)` docs:
    - Connect `std::net::TcpStream` to `127.0.0.1:2947` (make the host configurable later if it ever matters; hardcode localhost for now — gpsd is virtually always local)
    - Write `?WATCH={"enable":true,"json":true};\n` to enable streaming
    - Read newline-delimited JSON via `BufReader::lines()`; parse each line's `"class"` field (via `serde_json`, add it to `Cargo.toml` alongside `serde`)
    - A `"class":"TPV"` object is a fix report; `"mode"` 0/1 = no fix (treat as not-yet-available, keep reading), 2 = 2D fix, 3 = 3D fix (both usable) — take the first `TPV` with `mode >= 2`. Fields `lat`/`lon`/`altHAE` (or `alt`) are plain top-level numbers when present, simply *absent* (not `null`) when not — use `Option` fields on the deserialize struct, not `#[serde(default)]` guessing
  - [x] Set a connect timeout (e.g. a few seconds) and a read timeout so a hung/unreachable gpsd doesn't block the fallback chain indefinitely — map both timeout and connection-refused to `LocationError::Unavailable`
  - [x] **TPV parsing IS unit-testable** without a live gpsd — write tests against captured sample JSON lines (a real `TPV` line, a `mode: 0` no-fix line that should be skipped, a line missing `lat`/`lon`). The TCP connection itself is harder to test without a mock server; a lightweight test spinning up a local `TcpListener` on an ephemeral port that writes a canned response is a nice-to-have if time allows, not required — the parsing logic is the part with real risk (silent field-name typos), and that's covered either way
- [x] Task 6: Implement fallback orchestration in `app/` (AC: #1, #2, #3 — this is the actual behavioral contract FR4 cares about)
  - [x] In `src/app/mod.rs`: a plain function is enough for this story — don't invent an `AircraftStateManager` struct yet, Story 1.3+ introduces it when it actually has state to manage. Suggested signature: `pub fn resolve_location(sources: &[Box<dyn LocationSource>]) -> Result<Location, LocationResolutionError>`, where `LocationResolutionError` (a new small type, not `LocationError` itself) carries the attempt history — e.g. `pub struct LocationResolutionError { pub attempts: Vec<(&'static str, LocationError)> }` — so a caller can see all three sources were tried and why each failed, not just the last one
  - [x] Tries each source **in priority order** (the slice's order is the priority — the caller, wired up in the next bullet, is what defines that order as Manual → Geoclue → GPSD), returning the first `Ok(Location)` or the full attempt history if all fail
  - [x] This is genuinely unit-testable and should be tested thoroughly: write 2-3 fake `LocationSource` implementations (test doubles, not real adapters) returning canned `Ok`/`Err` in different combinations, and assert: (a) first-source-succeeds short-circuits without calling the rest, (b) first-fails-second-succeeds skips correctly, (c) all-fail returns `LocationResolutionError` with all 3 attempts recorded (AC #3)
  - [x] No app restart is required to re-attempt (AC #2) — satisfied by construction if this function can simply be called again; don't build any restart-requiring caching/memoization into it for this story
  - [x] **Wire it up — this is not optional.** `src/main.rs` (or `FlightScopeApp::new` in `src/ui/mod.rs`) must actually call `Config::load(default_config_path())` and then `app::resolve_location(&[...])` with the three real adapters in priority order, and log the outcome (`log::info!` for success, `log::warn!` with the attempt history for failure). Without this, every piece built in Tasks 1-5 is dead code that AC #1 ("given the app starts, it attempts location sourcing") is never actually true for — passing unit tests alone does not satisfy AC #1, since AC #1 is about what happens when the *app* starts, not what a test harness calls in isolation. It's fine — expected, even — for the result to not affect any UI yet (Main List doesn't exist until Story 1.4); logging the outcome is enough to prove AC #1/#2/#3 for this story
- [x] Task 7: Manual verification (AC: #1, #2, #3, #4 — verifying the real wiring from Task 6's last bullet, not just unit tests)
  - [x] `cargo build`, `cargo test`, `cargo clippy --all-targets` all clean — same bar Story 1.1 left the codebase at; don't regress it
  - [x] With no config file present: run the app, confirm the log shows all three sources attempted and failed (Manual: `NotConfigured`; Geoclue/GPSD: `Unavailable`, since neither is installed on this dev machine), and the app does **not** crash or hang — `Config::load` returning sane defaults is a prerequisite unit test, but this is the end-to-end check that the whole chain actually runs at startup
  - [x] With a config file at the resolved path (see Task 1) setting `location` (manual coordinates): run the app, confirm the log shows `ManualSource` resolving immediately and Geoclue/GPSD are never attempted (short-circuit)
  - [x] With an invalid `detection_radius_km` (e.g. `0` or negative) in config: confirm `Config::load` returns `ConfigError::InvalidRadius`, not a panic, and the app logs it clearly rather than crashing
  - [x] Geoclue/GPSD resolving a *real* location (as opposed to correctly reporting "unavailable") is **optional** — neither daemon is installed on this dev machine; if Billy wants to verify those specific adapters end-to-end against a real Geoclue/gpsd install later, that's a follow-up, not part of finishing this story. What *is* required here is that both adapters fail gracefully (not crash/hang) when their service is absent, which is exactly this dev machine's real state

### Review Findings

- [x] [Review][Patch] NaN `detection_radius_km` bypasses the `<= 0.0` validation check (IEEE754: `NaN <= 0.0` is always false) [src/config.rs:82]
- [x] [Review][Patch] Location resolution runs synchronously before the eframe window is created — a hung/slow Geoclue (e.g. an unanswered polkit consent prompt) or a firewalled GPSD port would stall app startup for seconds or indefinitely, regressing Story 1.1's NFR1 cold-start budget [src/main.rs]
- [x] [Review][Patch] `GeoclueSource::fetch_inner` skips `client.stop()` on any error after a successful `start()` (early `?` return), leaking an active Geoclue client session [src/adapters/location/geoclue.rs]
- [x] [Review][Patch] `GeoclueSource` reads the `Location` property immediately after `Start()` with no wait for a fix — likely returns an unset/invalid path on a real Geoclue install [src/adapters/location/geoclue.rs]
- [x] [Review][Patch] `ManualSource` importing `crate::config::Config` violates architecture AD-1 ("adapters depend on domain/ports only") — `config` is neither [src/adapters/location/manual.rs:4]
- [x] [Review][Patch] `#[serde(default)]` on gpsd's `Option` fields contradicts Task 5's own explicit instruction not to use it (functionally inert, but self-contradictory) [src/adapters/location/gpsd.rs]
- [x] [Review][Patch] `connection_refused_maps_to_unavailable` test does real network I/O against a hardcoded live port (127.0.0.1:2947) instead of the mock `TcpListener` Task 5 flagged as the safer alternative [src/adapters/location/gpsd.rs]
- [x] [Review][Patch] An invalid `detection_radius_km` discards the *entire* parsed config, including an otherwise-valid manual `[location]` — a radius typo silently loses the user's location too [src/config.rs]
- [x] [Review][Patch] Debug Log Reference's test-count breakdown is arithmetically wrong (gpsd has 7 tests, not 6; total of 28 is correct but the narrative explaining it isn't) [story file, Dev Agent Record]
- [x] [Review][Patch] Codebase was not run through `cargo fmt` — 3 files have formatting diffs [src/adapters/location/gpsd.rs, src/ui/mod.rs, src/ui/theme.rs]
- [x] [Review][Patch] `ManualLocation` derives an unused `Default` (`(0.0, 0.0)` = Null Island — a footgun for a future caller) [src/config.rs]
- [x] [Review][Patch] No test coverage on the actual startup wiring (source priority order, config→sources composition) — only manual, since-deleted verification [src/main.rs, src/app/mod.rs]
- [x] [Review][Defer] GeoclueSource doesn't check latitude/longitude for NaN (only altitude does) [src/adapters/location/geoclue.rs] — deferred, low practical risk when Geoclue does succeed
- [x] [Review][Defer] No range validation ([-90,90]/[-180,180]) on gpsd-parsed or config-supplied coordinates [src/adapters/location/gpsd.rs, src/config.rs] — deferred, no current consumer of these values before Story 1.4
- [x] [Review][Defer] No write timeout on the gpsd socket write, only a read timeout [src/adapters/location/gpsd.rs] — deferred, tiny fixed write, low practical blocking risk
- [x] [Review][Defer] gpsd `"class":"ERROR"` responses aren't fast-failed, fall through to MAX_LINES/timeout [src/adapters/location/gpsd.rs] — deferred, latency-only, not a correctness issue
- [x] [Review][Defer] D-Bus error-name matching uses `.contains()` rather than a more precise `.ends_with()` [src/adapters/location/geoclue.rs] — deferred, negligible real risk given D-Bus's namespaced error names
- [x] [Review][Defer] Geoclue's `Accuracy` D-Bus property is documented in Task 4 but never modeled in the proxy trait [src/adapters/location/geoclue.rs] — deferred, `Location` struct has no accuracy field to populate
- [x] [Review][Defer] `RADIUS_PRESETS_KM` is added but unused and untested (Epic 4 forward reference) [src/config.rs] — deferred, trivial const array, low risk

## Dev Notes

- **This story is the first to put real logic in `app/`.** Story 1.1 left it an empty stub; architecture AD-2 assigns `app/` sole ownership of source-fallback decisions, and this is the first FR that actually exercises that. Keep it minimal and focused on the fallback orchestration itself — don't reach ahead into aircraft-state management (Story 1.3+'s job).
- **Why no `tokio` in this story:** architecture AD-5 scopes the async requirement to "provider I/O and the refresh loop" (continuous aircraft polling). Location resolution here is a one-shot startup task; use `zbus`'s blocking API and plain blocking `std::net::TcpStream` for GPSD. Story 1.3 is where `tokio` actually earns its place in `Cargo.toml`. [Source: ARCHITECTURE-SPINE.md AD-5]
- **`serde` returning to `Cargo.toml`:** Story 1.1's code review flagged `serde`+`persistence` as an unused dependency and removed them. This story re-adds plain `serde` (no `persistence` feature — that's still unused; `eframe`'s window/app-state persistence is unrelated to config parsing) because `Config` genuinely needs it now. This is expected continuity, not a reversal of that review finding.
- **Geoclue2 D-Bus interface shape** (Manager/Client/Location, method and property names) was verified against the freedesktop.org Geoclue Reference Manual specifically for this story — see Task 4 for the exact shape. Do not guess the interface blind or reuse an assumed older/different shape.
- **No crate for GPSD clears the maintenance bar.** This was checked crate-by-crate against crates.io's API (not just docs.rs) for this story, following the same discipline the architecture review demanded after the `geoclue-zbus` incident. Hand-rolling against the plain-JSON protocol is the deliberate choice, not a shortcut — see Task 5 for the protocol details already researched.
- **Neither Geoclue nor gpsd is installed on this dev machine** (verified: no binaries, no systemd units). Don't let this block the story — `ManualSource` and the fallback orchestration (the parts that actually need testing) don't require either daemon. Geoclue/GPSD adapters should compile and handle "service unreachable" gracefully either way, which is itself the correct behavior to verify (a real e.g. laptop-with-no-Geoclue-running is exactly this state).
- **Settings UI is still Epic 4.** Like Story 1.1's radius/theme groundwork, this story reads config values but does not build any UI to edit them — that's Story 4.1.

### Project Structure Notes

- New files: `src/adapters/location/manual.rs`, `src/adapters/location/geoclue.rs`, `src/adapters/location/gpsd.rs` (replacing the placeholder comment in `src/adapters/location/mod.rs` with real `pub mod` declarations), plus real content in `src/ports/mod.rs`, `src/app/mod.rs`, `src/config.rs` (currently all stubs from Story 1.1).
- No new top-level modules — everything fits the architecture's existing Structural Seed. Stay inside `adapters/location/`; don't create a sibling `location/` at the crate root.

### Testing Standards Summary

- Continues Story 1.1's pattern: `#[cfg(test)] mod tests` colocated in the same file as the code under test.
- This story has real, valuable things to unit-test (unlike Story 1.1's mostly-structural scope): `Config` TOML parsing (valid/missing/invalid-radius cases), `ManualSource` (Some/None), GPSD TPV JSON parsing (good fix / no-fix / missing-fields), and — most importantly — the fallback orchestration in `app/` using fake `LocationSource` test doubles. `GeoclueSource`'s D-Bus I/O is the one piece that can't be automated here; say so explicitly in Completion Notes rather than silently skipping it.
- No CI gate required (architecture Deployment & Environments) — same as Story 1.1.

### References

- [Source: ARCHITECTURE-SPINE.md AD-2] — `app/` is sole owner of aircraft state *and* all source-fallback decisions (location, provider); `LocationSource` adapters report status via their own error shape, `app/` alone decides what to try next.
- [Source: ARCHITECTURE-SPINE.md AD-1] — adapters depend on `domain`/`ports` only; translate lower-level errors (e.g. `zbus::Error`) to the port's own error type at the adapter boundary.
- [Source: ARCHITECTURE-SPINE.md AD-6, Consistency Conventions] — the precedent for per-port dedicated error types (`CacheError` separate from `ProviderError`); `LocationError` follows the same discipline, not a third reuse of either.
- [Source: ARCHITECTURE-SPINE.md AD-5] — async/tokio scoped to provider I/O + refresh loop; not required for this story's one-shot location fetch.
- [Source: ARCHITECTURE-SPINE.md AD-7] — config parsed once at startup into a typed struct; no component re-reads the raw file afterward.
- [Source: ARCHITECTURE-SPINE.md Stack] — `toml` 1.1.x; `zbus` 5.x, hand-written `#[proxy]` trait, not `geoclue-zbus`.
- [Source: prd.md FR4] — location sourcing priority order and the "falls back without restart" consequence.
- [Source: prd.md FR5] — Detection Radius presets/custom value + observer altitude.
- [Source: epics.md Epic 1 / Story 1.2] — acceptance criteria origin (narrowed here per the Implementation Readiness report's finding that the original AC's "bounds subsequent aircraft queries" phrasing wasn't verifiable until Story 1.4 exists — see AC #4's rewording).
- [Source: freedesktop.org Geoclue Reference Manual — Manager/Client/Location D-Bus interfaces] — verified for this story via web research; exact method/property names in Task 4.
- [Source: gpsd_json(5) — gpsd's own wire-protocol documentation] — `?WATCH` command, `TPV` message shape; verified for this story via web research.
- [Source: crates.io API, checked per-crate for this story] — no GPSD Rust crate (`gpsd_proto`, `gpsd_client`, `gpsd`, `unbounded-gpsd`, `gpsd-json`) clears the maintenance bar; hand-rolling is the deliberate choice.

### Previous Story Intelligence (from Story 1.1)

- Module skeleton is in place and compiles: `src/{domain,ports,app,config.rs,ui/{mod.rs,theme.rs}}`, `src/adapters/{mod.rs,providers/mod.rs,location/mod.rs,cache/mod.rs}` — all currently doc-comment-only stubs this story starts filling in (`ports`, `app`, `config.rs`, `adapters/location/`).
- Established pattern: `theme::Palette::for_theme(dark_mode)` in `src/ui/theme.rs` consolidates what used to be duplicated dark/light color selection — a precedent for this story's own "don't duplicate the fallback logic per-call-site" instinct (Task 6).
- Established pattern: "X arrives in Epic 4" is the correct phrasing when a story reads config but doesn't build the UI to edit it — reused verbatim in this story's Dev Notes.
- Review-cycle lesson carried forward: don't add a dependency (or a feature flag on one) before something in the story actually uses it — this is why `persistence` isn't being re-added alongside `serde` here.
- `cargo build` / `cargo test` / `cargo clippy --all-targets` all clean as of the last commit (`bf676fa`) — 7/7 tests passing. Keep it that way; this story should leave the same three commands clean.

### Git Intelligence Summary

- Recent commit style (last 3): `bf676fa Implement Story 1.1: project scaffold and app shell`, `1e3097a Refresh BMAD module install...`, `6630362 Add epics/stories, implementation readiness report, and sprint status` — imperative-mood single-line summary, multi-paragraph body explaining what/why, no `Co-Authored-By` trailer added manually (the harness adds its own attribution on request).
- Story 1.1's commit body included an explicit "Reviewed and approved; N follow-ups applied" paragraph when review fixes landed in the same commit as the implementation — worth mirroring if this story's review also lands fixes before commit.

## Dev Agent Record

### Agent Model Used

Claude (Sonnet 5), via `bmad-dev-story`.

### Debug Log References

- `cargo build` / `cargo build --release`: clean, 0 errors. Also fixed a pre-existing `float_literal_f32_fallback` `future_incompatible` warning in `src/ui/theme.rs` (carried over from Story 1.1, not introduced by this story) while in the area — Rust's compiler flagged it as becoming a hard error in a future release.
- `cargo test`: 31/31 passing (7 from Story 1.1 [`ui::tests` + `ui::theme::tests`] + 21 from initial Story 1.2 implementation [6 config, 3 manual, 1 geoclue, 7 gpsd, 4 app fallback-orchestration] + 3 added during code review [2 config: NaN-radius rejection and partial-config preservation on an invalid radius; 1 `main.rs`: source-composition ordering]).
- `cargo clippy --all-targets`: 0 errors.
- Manual verification (Task 7), all three scenarios run against the real debug/release binaries on this machine:
  1. No config file: log shows all three sources attempted in order (`manual (not configured), geoclue (unavailable), gpsd (unavailable)`), app stays alive.
  2. Config with manual `[location]`: log shows immediate resolution, Geoclue/GPSD never attempted (short-circuit confirmed).
  3. Config with `detection_radius_km = 0.0`: log shows a clear `ConfigError::InvalidRadius` warning, app falls back to defaults and continues (no panic).

### Completion Notes List

- ✅ All 7 tasks complete, all 5 ACs satisfied.
- **Real-world error-mapping fix found during Task 7, not anticipated by the story:** the first manual run against this Geoclue-less machine returned `zbus::Error::MethodError` with name `org.freedesktop.DBus.Error.ServiceUnknown` (the service isn't registered on the bus at all — the common "no daemon installed" case), which `map_zbus_error`'s original match arms didn't recognize and fell through to `LocationError::Other(<raw D-Bus string>)`. Added a `ServiceUnknown`/`NameHasNoOwner` arm mapping to `LocationError::Unavailable`, which is what the story's own Task 7 expectations assumed in the first place. This is exactly why Task 4 scoped Geoclue as "cannot be meaningfully unit-tested without a live system" but still worth running manually — the gap only surfaced by actually running it.
- **`AircraftStateManager` deliberately not introduced.** Task 6 explicitly allowed a plain function; `app::resolve_location` is free-standing, no struct. Story 1.3+ introduces the real state-holding struct when there's aircraft state to manage.
- **`LocationResolutionError` (new type, not reusing `LocationError`)** carries the full 3-source attempt history rather than just the last failure — implemented exactly as the story's suggested signature described.
- **zbus blocking API:** used `zbus::blocking::Connection` + the auto-generated `*ProxyBlocking` structs (e.g. `ManagerProxyBlocking::new(&conn)`, `ClientProxyBlocking::builder(&conn).path(...)?.build()?` for the two dynamic-path interfaces). No extra feature flag was needed on `zbus = "5.18"` to get the blocking API — it's available by default in 5.18.x. `tokio` was not added to `Cargo.toml`, consistent with Dev Notes.
- **Config file path resolved via XDG conventions** (`$XDG_CONFIG_HOME/flightscope/config.toml`, falling back to `$HOME/.config/flightscope/config.toml`), computed with plain `std::env::var` — no `dirs`/`directories` crate added, per the story's explicit instruction.
- **Test config files created during Task 7 manual verification were cleaned up** (`~/.config/flightscope/` removed) — the dev machine is back to its pre-verification "no config" state.

### File List

**New:**
- `src/adapters/location/manual.rs`
- `src/adapters/location/geoclue.rs`
- `src/adapters/location/gpsd.rs`

**Modified:**
- `Cargo.toml` (added `serde`, `toml`, `zbus`, `serde_json`)
- `Cargo.lock`
- `src/config.rs` (stub → real `Config`/`ManualLocation`/`ConfigError`, `Config::load`, `default_config_path`)
- `src/ports/mod.rs` (stub → real `Location`, `LocationError`, `LocationSource`)
- `src/app/mod.rs` (stub → real `resolve_location`, `LocationResolutionError`)
- `src/adapters/location/mod.rs` (placeholder comment → `pub mod` declarations)
- `src/main.rs` (wired up `resolve_and_log_location` at startup)
- `src/ui/theme.rs` (unrelated-to-this-story `f32` literal fix, see Debug Log References)

## Change Log

- 2026-07-22: Story implemented — `Config`/TOML parsing with XDG-based path resolution, `LocationSource` port, three real adapters (manual/Geoclue2-via-zbus/GPSD-via-hand-rolled-TCP-JSON), `app/`-owned fallback orchestration with full attempt-history error reporting, wired into app startup and manually verified against this (Geoclue/gpsd-less) dev machine. One real bug (D-Bus `ServiceUnknown` error-mapping gap) found and fixed during manual verification. Status: `ready-for-dev` → `review`.
- 2026-07-22: Code review (`bmad-code-review`) applied all 12 patch findings: location resolution moved to a background thread so it can't stall window creation; `GeoclueSource` now polls `Client.Location` for an actual fix instead of reading it immediately after `Start()`, and always calls `Stop()` (including on error/timeout paths, fixing a session leak); `ManualSource` now takes a plain `Option<Location>` instead of `&Config` (architecture AD-1); NaN `detection_radius_km` is now rejected alongside `<= 0.0`; an invalid radius no longer discards an otherwise-valid manual `[location]`; removed redundant `#[serde(default)]` on gpsd's `Option` fields; removed `ManualLocation`'s unused `Default`; the gpsd connection-refused test now uses a dropped ephemeral-port listener instead of touching the real port; added a startup-wiring test for source-composition order; ran `cargo fmt`; corrected this file's test-count arithmetic. 7 findings deferred to `deferred-work.md`, 4 dismissed as review noise (see Review Findings below). Status: `review` → `done`.
