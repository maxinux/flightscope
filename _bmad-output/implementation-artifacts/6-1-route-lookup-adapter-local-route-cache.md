---
baseline_commit: 4be89fe93e21ec1e5ea2c9dc27a9cc591b071dbd
---

# Story 6.1: Route Lookup Adapter + Local Route Cache

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a user,
I want FlightScope to know where a nearby aircraft is coming from and going to,
so that its route can be shown on the FIDS display.

## Acceptance Criteria

1. **Given** a valid callsign, **when** FlightScope looks up its route, **then** it queries `adsbdb.com`'s callsign endpoint (`GET https://api.adsbdb.com/v0/callsign/{callsign}`, no authentication required) via a new `RouteLookup` port + `AdsbdbSource` adapter (`adapters/route/adsbdb.rs`), normalizing the response into a new `ports::Route` type (origin/destination airport name + ICAO + IATA code, airline name) — no provider-identity branching outside this file (AD-3).
2. **Given** an unrouted or unknown callsign, **when** the lookup returns HTTP 404 (`adsbdb.com`'s documented "unknown callsign" response), **then** it returns `RouteLookupError::NotFound`, not a hard failure — a large fraction of real-world callsigns (GA, military, some cargo) genuinely have no route on record; this is a common, expected outcome the caller must handle gracefully, not an error condition.
3. **Given** a callsign whose route was already looked up recently, **when** it's looked up again, **then** the result is served from a new local SQLite cache (`RouteCache` port, implemented alongside the existing `Cache` port on `SqliteCache` via a new `route_cache` table keyed by callsign) rather than re-querying `adsbdb.com` — routes for a scheduled-airline callsign rarely change flight-to-flight, so a multi-day cache lifetime is appropriate, a deliberately different shape/purpose than the aircraft-position `Cache`'s own latest-snapshot semantics (AD-6), not a repurposing of it.

## Tasks / Subtasks

- [x] Task 1: Add `Route`, `RouteLookupError`, `RouteLookup`, `RouteCacheError`, `RouteCache` to `ports/mod.rs` (AC: #1, #2, #3)
  - [x] Subtask 1.1: `pub struct Route` — `origin_icao: String`, `origin_iata: Option<String>`, `origin_name: String`, `destination_icao: String`, `destination_iata: Option<String>`, `destination_name: String`, `airline_name: Option<String>`. `#[derive(Debug, Clone, PartialEq)]`. Origin/destination ICAO code and name are required (non-`Option`) since `adsbdb.com`'s documented schema always returns both together when a route is found at all (verified live during this story's creation — see Dev Notes); `iata_code` is kept `Option` since not every airport in the dataset carries one (a disclosed, conservative choice — the docs don't explicitly mark it nullable, but real-world small/regional airports commonly lack IATA codes). `airline_name` is `Option` since `adsbdb.com`'s own schema documents `airline` as nullable.
  - [x] Subtask 1.2: `#[derive(Debug)] pub enum RouteLookupError { NotFound, Unavailable, MalformedResponse }` — same 3-variant-plus-`NotFound` shape/naming discipline `ProviderError`/`LocationError` already established (AD-6: every port gets its own dedicated error type, never conflated with another port's). Implement `Display`/`std::error::Error` matching the existing pattern for `ProviderError` exactly.
  - [x] Subtask 1.3: `pub trait RouteLookup { fn name(&self) -> &'static str; fn lookup_route(&self, callsign: &str) -> impl std::future::Future<Output = Result<Route, RouteLookupError>>; }` — same `impl Future` (not `async fn` sugar) shape `AircraftProvider::fetch` already uses, and for the identical reason documented on that trait (avoids `warn(async_fn_in_trait)` on a `pub` trait).
  - [x] Subtask 1.4: `#[derive(Debug)] pub enum RouteCacheError { Unavailable(String), QueryFailed(String) }` — exact same shape as the existing `CacheError`, but its own distinct type (AD-6 discipline: a route-cache failure and an aircraft-cache failure must stay distinguishable to whatever calls either).
  - [x] Subtask 1.5: `pub trait RouteCache { fn upsert_route(&self, callsign: &str, route: &Route) -> Result<(), RouteCacheError>; fn get_route(&self, callsign: &str) -> Result<Option<(Route, chrono::DateTime<chrono::Utc>)>, RouteCacheError>; }` — `get_route` returns the cached timestamp alongside the `Route`, not just the `Route` alone. This story does **not** implement any staleness/TTL policy — matching the exact precedent `Cache`'s own `get_all_aircraft` already set (a "dumb" store; `app/` alone decides what counts as too old, via `MAX_CACHE_FALLBACK_AGE_SECONDS` in `app/mod.rs`, AD-2). Story 6.2 is where a route-cache staleness policy gets built and applied — do not add one here.

- [x] Task 2: Implement `AdsbdbSource` adapter (AC: #1, #2)
  - [x] Subtask 2.1: New file `src/adapters/route/adsbdb.rs`, new file `src/adapters/route/mod.rs` (`pub mod adsbdb;`), add `pub mod route;` to `src/adapters/mod.rs` (currently `pub mod cache; pub mod location; pub mod providers;` — add the new line, alphabetical order).
  - [x] Subtask 2.2: `pub struct AdsbdbSource { client: reqwest::Client }`, `AdsbdbSource::new()` builds a `reqwest::Client` with a timeout (mirror `adsb_exchange.rs`'s `REQUEST_TIMEOUT`/graceful-fallback-to-default-client pattern exactly — no credentials needed here, `adsbdb.com` requires no auth). `impl Default` calling `new()`, matching every other adapter's precedent.
  - [x] Subtask 2.3: `impl RouteLookup for AdsbdbSource`. `name()` returns `"adsbdb"`. `lookup_route(&self, callsign: &str)`:
    - Guard: if `callsign.trim().is_empty()`, return `Err(RouteLookupError::NotFound)` immediately, no network call (cheap guard before I/O, same "guard before doing work" precedent `adsb_exchange.rs`'s missing-API-key check already establishes for its own trait method).
    - `GET https://api.adsbdb.com/v0/callsign/{callsign}` (plain `format!`, no URL-encoding crate needed — callsigns are already alphanumeric/URL-safe, matching `adsb_exchange.rs`'s own precedent of not pulling in a URL-encoding dependency for this exact reason).
    - If the response status is `404 Not Found`, return `Err(RouteLookupError::NotFound)` **before** attempting to parse the body (the 404 body is a different, incompatible JSON shape — `{"response": "unknown callsign"}`, a bare string, not the object shape the success case has — do not try to deserialize it as the success type).
    - For any other non-success status, return `Err(RouteLookupError::Unavailable)` (a small `map_error_status`-equivalent pure function, mirroring `adsb_exchange.rs`/`opensky.rs`'s established pattern, but simpler here since there's no rate-limit-specific status to distinguish — `adsbdb.com`'s docs describe no rate limiting).
    - On success, deserialize into raw types matching the verified live response shape (see Dev Notes' exact JSON below) and normalize into `ports::Route` via a private `normalize()` function, mirroring `adsb_exchange.rs`/`opensky.rs`'s exact `normalize(raw) -> Option<Route>` style (though here, since the top-level shape is a single route not a batch, this should return `Result<Route, RouteLookupError::MalformedResponse>` for a response that parses as JSON but is missing an expected field, rather than silently dropping — there's no "batch" to preserve partial results from here).
  - [x] Subtask 2.4: Unit tests (mirror `adsb_exchange.rs`'s established structure exactly): `name_is_adsbdb`; `lookup_route_with_empty_callsign_returns_not_found_without_any_network_call` (uses the same `block_on`-via-current-thread-runtime test helper pattern); a `map_error_status`-equivalent function's pure unit tests (404→NotFound is handled by the dedicated status check *before* this function is even called — write that as its own explicit test using a hand-built `reqwest::StatusCode`, not routed through the generic non-success mapper); `normalize()` tests against a realistic sample JSON fixture (see Dev Notes for the exact verified response body) covering: a full route with airline present, a route with `airline: null`, and a malformed/missing-field response mapping to `MalformedResponse`.

- [x] Task 3: Extend `SqliteCache` with `RouteCache` (AC: #3)
  - [x] Subtask 3.1: Add a `route_cache` table (`CREATE TABLE IF NOT EXISTS route_cache (callsign TEXT PRIMARY KEY, origin_icao TEXT NOT NULL, origin_iata TEXT, origin_name TEXT NOT NULL, destination_icao TEXT NOT NULL, destination_iata TEXT, destination_name TEXT NOT NULL, airline_name TEXT, cached_at TEXT NOT NULL)`) to `adapters/cache/sqlite.rs`'s schema creation — the existing `CREATE_TABLE_SQL` constant + `from_connection`'s `conn.execute_batch(...)` call currently only creates `aircraft_cache`; either extend `CREATE_TABLE_SQL` to a multi-statement string (semicolon-separated, `execute_batch` already supports multiple statements per call) or add a second constant + a second `execute_batch` call — either is fine, pick whichever reads more clearly, but both tables must exist after `SqliteCache::open`/`open_in_memory`.
  - [x] Subtask 3.2: `impl RouteCache for SqliteCache` — `upsert_route` does `INSERT OR REPLACE INTO route_cache (...)` (exact same upsert-semantics precedent `Cache::upsert_aircraft` already uses), storing `cached_at` as the current UTC time (`chrono::Utc::now()`, formatted the same way `aircraft_cache.data_timestamp` already is — via `rusqlite`'s `chrono` feature, already an active `Cargo.toml` feature, no new dependency). `get_route` does a `SELECT ... WHERE callsign = ?1` returning `Option<(Route, DateTime<Utc>)>` via `.optional()`, matching `Cache::get_aircraft`'s exact existing pattern.
  - [x] Subtask 3.3: Unit tests (mirror the existing `Cache` test suite in the same file exactly, same `TempCacheDb` helper reused — this is the same physical `cache.db`/`SqliteCache`, just a second trait on it): `get_route_for_never_inserted_callsign_returns_none`; `upsert_then_get_route_round_trips_every_field`; `upsert_then_get_route_preserves_the_cached_at_timestamp` (assert the returned timestamp is close to `Utc::now()` at insert time, same "sub-second timestamp precision" concern the aircraft-cache tests already cover); `second_upsert_for_the_same_callsign_updates_rather_than_duplicates` (mirrors the existing aircraft-cache test of the identical name/concern); `route_cache_and_aircraft_cache_coexist_in_the_same_database` (a new concern specific to this story — insert into both tables via the same `SqliteCache` instance, confirm both are independently readable, proving the two `CREATE TABLE IF NOT EXISTS` statements don't clash).

- [x] Task 4: Manual verification + full test/lint pass
  - [x] Subtask 4.1: `cargo test` — full suite green, including every new `ports::`, `adapters::route::adsbdb::`, and `adapters::cache::sqlite::` unit test.
  - [x] Subtask 4.2: `cargo fmt --check` and `cargo clippy --all-targets` clean.
  - [x] Subtask 4.3: Manually exercise a real `AdsbdbSource::lookup_route` call against the live API (no credentials needed — `adsbdb.com` requires none) via a temporary `#[ignore]`d scratch test, e.g. `lookup_route("UAL123")`, confirming it returns a real, sensible route; also exercise a genuinely unrouted/nonsense callsign to confirm the `NotFound` path is reachable against the real service, not just the unit-test fixture. Remove the scratch test before finishing, same "manual verification, not part of the permanent suite" treatment Story 5.1 already established for this exact situation.

## Dev Notes

- **This story is adapter-only, deliberately not wired into `app/`/`ui/` yet.** Neither `AdsbdbSource` nor the new `RouteCache` methods are called from anywhere in the running app until Story 6.2 adds the top-5 route-lookup-and-cache orchestration to `AircraftStateManager`'s polling cycle and the new FIDS view. Do not wire either in this story — that scope split mirrors Epic 5's own Story 5.1/5.2 split (build the adapter, then wire selection/orchestration), already a proven pattern in this codebase.
- **Architecture invariants this story must follow** (from `_bmad-output/planning-artifacts/architecture/architecture-FlightScope-2026-07-21/ARCHITECTURE-SPINE.md`):
  - AD-1: `adapters/*` depend on `domain/`+`ports/` only, never on a sibling adapter — `adapters/route/adsbdb.rs` must not import anything from `adapters/providers/*`, `adapters/location/*`, or `adapters/cache/*`.
  - AD-3: "every aircraft data source... implements [its port]. No provider-identity branching exists outside that provider's own adapter module." `adsbdb.rs` is the only file that should know `adsbdb.com`'s endpoint shape or response format.
  - AD-5: `tokio` owns I/O; `lookup_route` must be genuinely async (the trait's `impl Future` return, same shape `AircraftProvider`/`ports/mod.rs` already document).
  - AD-6: every port gets its own dedicated error type, never conflated with another port's (this story adds two: `RouteLookupError`, `RouteCacheError`, neither reused from `ProviderError`/`CacheError`). Cache stays "dumb" — staleness/TTL policy is `app/`'s job (AD-2), not the cache adapter's, exactly as `Cache`/`CacheError` already established for aircraft data.
- **`ports::AircraftProvider`/`ports::Cache`** (`src/ports/mod.rs`) — the structural templates this story's two new port traits mirror. `AircraftProvider::fetch`'s `impl Future` shape and doc-comment reasoning apply identically to `RouteLookup::lookup_route`. `Cache::upsert_aircraft`/`get_aircraft`'s upsert-semantics and `.optional()` query pattern apply identically to `RouteCache::upsert_route`/`get_route`.
- **`adapters/providers/adsb_exchange.rs` is the structural template for `adsbdb.rs`** — read it in full before starting. Match its shape: a private `normalize()` function, a private status-mapping pure function, `#[cfg(test)] mod tests` covering every pure function exhaustively, a `test_source()`-style bypass constructor if needed (this adapter needs no credentials, so a plain `AdsbdbSource::new()` may already be sufficient for every test — confirm during implementation whether a separate test constructor is actually needed before adding one unnecessarily).
- **`adapters/cache/sqlite.rs` is the structural template for the `RouteCache` implementation** — read it in full before starting. Reuse its exact `TempCacheDb` test helper, its `.optional()` query pattern, its `INSERT OR REPLACE` upsert pattern, and its `row_to_X`-style row-mapping helper convention (a `row_to_route` function analogous to the existing `row_to_aircraft`, to keep `upsert_route`'s write-side field order and `get_route`'s read-side field order from silently drifting apart, same reasoning `row_to_aircraft`'s own doc comment already documents).
- **`adsbdb.com` API specifics** (verified live against the real API during this story's creation — both the success and 404 paths were actually hit, not assumed from docs alone):
  - Endpoint: `GET https://api.adsbdb.com/v0/callsign/{callsign}` (no authentication).
  - Verified real success response (`callsign=UAL123`):
    ```json
    {"response":{"flightroute":{"callsign":"UAL123","callsign_icao":"UAL123","callsign_iata":"UA123","airline":{"name":"United Airlines","icao":"UAL","iata":"UA","country":"United States","country_iso":"US","callsign":"UNITED"},"origin":{"country_iso_name":"US","country_name":"United States","elevation":152,"iata_code":"ANC","icao_code":"PANC","latitude":61.1744,"longitude":-149.996002,"municipality":"Anchorage","name":"Ted Stevens Anchorage International Airport"},"destination":{"country_iso_name":"US","country_name":"United States","elevation":672,"iata_code":"ORD","icao_code":"KORD","latitude":41.9786,"longitude":-87.9048,"municipality":"Chicago","name":"Chicago O'Hare International Airport"}}}}
    ```
    Only `airline.name`, `origin.icao_code`/`iata_code`/`name`, `destination.icao_code`/`iata_code`/`name` are needed for `ports::Route` — every other field (`elevation`, `latitude`/`longitude`, `municipality`, `country_*`, `callsign_icao`/`callsign_iata`, `airline.icao`/`iata`/`country`/`callsign`) is out of this story's scope; let `serde` ignore them (no `deny_unknown_fields`).
  - Verified real 404 response (`callsign=ZZZZZZ99`, HTTP 404): `{"response":"unknown callsign"}` — a **different, incompatible shape** from the success case (a bare string, not an object with `flightroute`) — this is exactly why the status-code check must happen *before* attempting to deserialize as the success type, not as a fallback after a failed parse.
  - No API key, no documented rate limit, MIT-licensed public project (github.com/mrjackwills/adsbdb).
- **Testing standard**: this codebase holds pure functions (parsing/normalization, status mapping) to an exhaustive-unit-test bar; only the genuine network I/O gets the established "manually verified, isolated to a narrow function" carve-out (`adsb_exchange.rs`/`opensky.rs`/`geoclue.rs`'s own precedent). `adsbdb.com` needs no credentials, so — unlike Story 5.1's OpenSky work — the manual live-verification step in Task 4 needs no environment setup beyond network access.

### Project Structure Notes

- New file: `src/adapters/route/adsbdb.rs`.
- New file: `src/adapters/route/mod.rs` (`pub mod adsbdb;`).
- Updated file: `src/adapters/mod.rs` — add `pub mod route;`.
- Updated file: `src/ports/mod.rs` — add `Route`, `RouteLookupError`, `RouteLookup`, `RouteCacheError`, `RouteCache` (no changes to any existing type).
- Updated file: `src/adapters/cache/sqlite.rs` — add the `route_cache` table + `impl RouteCache for SqliteCache` (no changes to the existing `aircraft_cache` table or `impl Cache for SqliteCache`).
- No `Cargo.toml` changes — `reqwest` (HTTP + JSON), `serde`/`serde_json` (deserialization), `chrono` (timestamps, already used via `rusqlite`'s `chrono` feature) are all already dependencies, reused exactly as the existing adapters already use them.

### References

- [Source: src/ports/mod.rs] — `AircraftProvider`/`Cache` trait definitions this story's new traits structurally mirror.
- [Source: src/adapters/providers/adsb_exchange.rs] — structural/stylistic template for `adsbdb.rs` (normalize/status-mapping/test patterns).
- [Source: src/adapters/cache/sqlite.rs] — structural/stylistic template for the `RouteCache` implementation.
- [Source: _bmad-output/planning-artifacts/architecture/architecture-FlightScope-2026-07-21/ARCHITECTURE-SPINE.md#AD-1, #AD-2, #AD-3, #AD-5, #AD-6] — governing architecture rules for this story.
- [Source: _bmad-output/planning-artifacts/epics.md#Epic-6] — this story's parent epic and AC source.
- adsbdb.com API (external, verified live during this story's creation via direct `curl` requests against the real service — both success and 404 paths hit): https://api.adsbdb.com/v0/callsign/{callsign}; see this story's Dev Notes for the exact verified response bodies. Source project: https://github.com/mrjackwills/adsbdb (MIT licensed).

## Dev Agent Record

### Agent Model Used

Claude Sonnet 5

### Debug Log References

None -- no debugging blockers encountered; implementation proceeded task-by-task as specified.

### Completion Notes List

- Task 1: Added `Route`, `RouteLookupError`, `RouteLookup`, `RouteCacheError`, `RouteCache` to `src/ports/mod.rs`, appended immediately after the existing `Cache` trait, mirroring `AircraftProvider`/`Cache`'s structural conventions exactly. No dedicated test cycle for this task (matches this codebase's convention: port-trait definitions have no `#[cfg(test)]` module of their own; they're exercised by the adapters that implement them in Tasks 2/3). Verified via `cargo build --lib`.
- Task 2: Implemented `AdsbdbSource` in `src/adapters/route/adsbdb.rs` (+ `src/adapters/route/mod.rs`, wired into `src/adapters/mod.rs`). One deliberate design choice beyond the story's literal text: `RawAirport`'s `icao_code`/`name` fields (and `RawAirline.name`) are `Option<String>` rather than required, so a genuinely malformed/incomplete response is caught by `normalize()` and mapped to `RouteLookupError::MalformedResponse` (with dedicated unit test coverage), rather than failing earlier at the `serde` deserialization layer with a less specific error -- this is what the story's Subtask 2.4 test list ("a malformed/missing-field response mapping to `MalformedResponse`" via `normalize()`) implied was needed. 10 new tests added, all passing.
- Task 3: Extended `src/adapters/cache/sqlite.rs`'s `CREATE_TABLE_SQL` to a multi-statement string adding the `route_cache` table (chose to extend the existing constant over a second constant/`execute_batch` call, per the story's own "pick whichever reads more clearly" latitude). Added `row_to_route` (mirroring `row_to_aircraft`'s doc-commented reasoning) and `impl RouteCache for SqliteCache`. 5 new tests added (mirroring the existing `Cache` suite plus the story-specified `route_cache_and_aircraft_cache_coexist_in_the_same_database` coexistence test), all passing.
- Task 4: Full suite green -- `cargo test --lib`: 278 passed, 0 failed. `cargo fmt --check` and `cargo clippy --all-targets` both clean (only pre-existing warnings in unrelated files: `ui/theme.rs`, `ui/compass.rs`). Live verification performed via a temporary `#[ignore]`d scratch test (`scratch_live_lookup_route_against_the_real_api`) run with `cargo test --lib ... -- --ignored --nocapture`, then removed before finishing:
  - `lookup_route("UAL123")` against the real `adsbdb.com` API returned `Ok(Route { origin_icao: "PANC", ..., destination_icao: "KORD", ..., airline_name: Some("United Airlines") })` -- a real, sensible route.
  - `lookup_route("ZZZZZZ99")` against the real API returned `Err(NotFound)`, confirming the 404 path is reachable against the live service, not just the unit-test fixture.
- This story is adapter-only, as designed -- `AdsbdbSource` and the new `RouteCache` methods are not called from anywhere in `app/`/`ui/` yet; that wiring is Story 6.2's scope.

### File List

- `src/ports/mod.rs` (modified)
- `src/adapters/mod.rs` (modified)
- `src/adapters/route/mod.rs` (new)
- `src/adapters/route/adsbdb.rs` (new)
- `src/adapters/cache/sqlite.rs` (modified)

### Review Findings

- [x] [Review][Patch] Vacuous 404-precedence test doesn't test what it claims [src/adapters/route/adsbdb.rs:179] — rewritten to `map_error_status_would_misclassify_404_as_unavailable_if_not_intercepted_first`, which actually exercises `map_error_status(NOT_FOUND)` and asserts the property that makes `lookup_route`'s dedicated pre-check necessary.
- [x] [Review][Patch] `SqliteCache`'s `RouteCache` methods don't trim `callsign`, unlike `RouteLookup::lookup_route` [src/adapters/cache/sqlite.rs:216] — both `upsert_route`/`get_route` now trim `callsign` before use; added `upsert_with_a_padded_callsign_is_found_by_get_with_the_trimmed_equivalent`.
- [x] [Review][Patch] `non_empty` checks trimmed emptiness but returns the untrimmed string [src/adapters/route/adsbdb.rs:150] — now returns the trimmed value; added `non_empty_trims_whitespace_off_a_non_empty_value`/`non_empty_maps_a_whitespace_only_value_to_none`.
- [x] [Review][Patch] Callsign spliced unencoded into the request URL with no format guard [src/adapters/route/adsbdb.rs:86] — `lookup_route` now rejects any non-alphanumeric callsign as `NotFound` before building the URL, same no-network-call guard already used for empty callsigns; added `lookup_route_with_a_non_alphanumeric_callsign_returns_not_found_without_any_network_call`.
- [x] [Review][Defer] Fallback `reqwest::Client::new()` has no timeout if the timeout-configured builder fails [src/adapters/route/adsbdb.rs:55] — deferred, pre-existing
- [x] [Review][Defer] No end-to-end HTTP-path test for `lookup_route` (only pure helpers are unit-tested) [src/adapters/route/adsbdb.rs] — deferred, pre-existing
- [x] [Review][Defer] `RouteCache`'s synchronous SQLite I/O vs. `RouteLookup`'s async trait shape [src/ports/mod.rs:252] — deferred, pre-existing
- [x] [Review][Defer] `INSERT OR REPLACE` is delete-then-insert under SQLite, causing rowid churn [src/adapters/cache/sqlite.rs:219] — deferred, pre-existing
- [x] [Review][Defer] `cached_at` round-trip test is a range check, not an exact-value round-trip [src/adapters/cache/sqlite.rs:436] — deferred, pre-existing
