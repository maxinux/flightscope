# Adversarial Review — ARCHITECTURE-SPINE.md (FlightScope)

**Reviewer stance:** adversary. Goal: construct pairs of "one level down" units that each obey every AD-1..AD-7 to the letter, yet build incompatibly with each other. Every pair below is a hole; each names the two units, how they diverge, severity, and a suggested new/tightened AD. Padding avoided — these are real coordination gaps a two-person (or two-session) hobby-project build would actually hit, not enterprise-scale nitpicks.

---

## Finding 1 — Cache port has an access rule (AD-6) but no data-shape contract

**Units:** Dev A implementing `adapters/cache/sqlite.rs` for FR-19 ("show last-seen aircraft when offline") vs. Dev B implementing the same file (or a later second cache-backed feature) needing historical track points to smooth/backfill trajectory prediction across a network gap (FR-20, FR-9–11).

**Divergence:** AD-6's rule is entirely about *access path* — "SQLite is reached only via the `Cache` port from `app/`." It says nothing about what the port stores. Dev A designs a latest-snapshot-per-`ICAO-hex` table (`UPSERT` semantics, one row per aircraft). Dev B needs a time-series table (`aircraft_hex, ts, lat, lon, alt, ...`) to reconstruct a track. Both go through the `Cache` port exclusively, both never let providers or UI touch SQLite directly — both satisfy AD-6 to the letter — but they are two incompatible schemas for the same file, and the `Cache` trait's method signatures (`get`/`put` singular snapshot vs. `insert_point`/`query_range`) can't serve both without one dev's code being silently wrong for the other's use case.

**Severity:** High — blocks FR-19/FR-20 simultaneously; whichever dev writes second either breaks the schema or forks a second table nobody asked for.

**Suggested fix:** Tighten AD-6 to pin the `Cache` port's entity shape, not just its access path — e.g. state explicitly whether FR-19/FR-20 require snapshot-only or time-series storage, and give the port's method signatures (or at minimum the stored record type name) in the spine itself, not left to the implementer.

---

## Finding 2 — Config "parsed once" (AD-7) says nothing about writes; Settings UI has no assigned owner for mutation

**Units:** Dev A implementing `ui/settings.rs` (user changes API key / refresh interval / detection radius live) vs. Dev B implementing `adapters/providers/adsb_exchange.rs` (reads its API key and refresh interval from `Config` at construction time).

**Divergence:** AD-7's rule — "the TOML config file is read once at startup into a typed `Config` struct... No component re-reads the raw file afterward" — governs re-*reading the raw file*, not mutation of the in-memory struct or propagation to already-constructed adapters. Dev A reasonably builds Settings around a live-mutable `Arc<RwLock<Config>>` that adapters subscribe to, since the user obviously must be able to change settings without restarting. Dev B, reading AD-7 literally ("parsed once... passed down to the components that need it"), treats the `Config` handed to their adapter at construction as a plain immutable value and caches the API key/interval as private fields — any runtime change from Settings is invisible until restart. Both are letter-compliant with AD-7; nobody wrote the rule that Settings-triggered config changes are a *write* that needs a designated owner (AD-2 explicitly scopes its single-writer rule to "aircraft state," not config).

**Severity:** High — Settings & Configuration is an MVP capability (FR-22) mapped only to AD-7 in the Capability→Architecture Map; this is the actual mechanism gap, not a deferred nice-to-have.

**Suggested fix:** New AD-8 (or extend AD-2/AD-7): "Config mutation flows through `app/`, the same single-writer that owns aircraft state; adapters read config via a subscription/reload signal (not a one-time copy), and `ui/settings.rs` never writes the TOML file or the `Config` struct directly." Also state explicitly whether Settings writes back to the TOML file, and when.

---

## Finding 3 — AD-2's "read-only snapshot" rule doesn't scope itself to aircraft state, leaving all future UI-local state (FR-14–18) unassigned

**Units:** two future devs implementing Search & Filters (FR-16/17) and Notifications (FR-18) under "Deferred," both following the Deferred section's own instruction: "Any future data-source-shaped capability follows AD-3; anything else lives in `app/`/`ui/`."

**Divergence:** AD-2 says "the Aircraft State Manager (`app/`) is the only writer of current aircraft state... the UI only renders a read-only snapshot," with no qualifier limiting "state" to *aircraft* state. Dev A reads it literally and routes every UI interaction — including search-box keystrokes and filter-toggle clicks — through `app/` as sole writer, since egui's own docs say nothing overrides this spine. Dev B treats AD-2 as scoped to aircraft data only (the obvious practical reading) and keeps search text, filter selection, and notification-rule-editing as ordinary local `ui/` state via egui's retained widget state, only pushing a finished rule to `app/` once confirmed. Both cite "anything else lives in `app/`/`ui/`" as their justification — the Deferred section's own escape hatch is exactly the ambiguity, not a resolution of it. The two resulting `ui/` modules have incompatible assumptions about whether `app/` needs a channel for every micro-interaction or only for finalized state changes.

**Severity:** Medium — doesn't block MVP (FR-1–13, FR-19–22 don't hinge on this), but it's the exact seam FR-14–18 will hit, and the spine's Deferred entry for FR-14–18 currently resolves nothing.

**Suggested fix:** Tighten AD-2's rule to explicitly scope it: "...the only writer of current **aircraft** state (the `NormalizedAircraft` set and its derived scores/predictions). Ephemeral UI-local state (search text, filter selection, expanded panels, in-progress form edits) is `ui/`'s own concern and is exempt from this rule; only *committed* user state that other components must observe (saved filters, notification rules) flows through `app/`."

---

## Finding 4 — `PredictionEngine`'s "return a result" (AD-4) doesn't pin the result's shape, and two MVP capabilities need different shapes

**Units:** Dev A implementing Trajectory Prediction (FR-9–11, "governed by AD-4") vs. Dev B implementing Spotting/Direction Assistance (FR-12–13, also "governed by AD-4," needing bearing/elevation for the compass view).

**Divergence:** AD-4's rule: `VisibilityScore` and `PredictionEngine` "take `NormalizedAircraft` + observer state as input and return a result." Dev A implements `predict(&NormalizedAircraft, &Observer) -> NormalizedAircraft` — a new, enriched aircraft record with a `predicted_position` field folded back in, since that's the simplest "no I/O, no mutation, return a result" reading and keeps one type flowing through the whole pipeline. Dev B implements `predict(&NormalizedAircraft, &Observer) -> PredictionResult` — a distinct struct carrying bearing/elevation/ETA, kept separate from `NormalizedAircraft` because compass/detail rendering (FR-12/13) needs derived geometry that isn't really "the aircraft," and joining it at render time avoids re-running prediction on every frame. Both are pure functions returning a result — both satisfy AD-4's wording exactly — but `app/`'s single mutable snapshot (AD-2) can only hold one shape. Whichever dev's code is integrated second either has to reshape their output to match, or `app/`'s snapshot type ends up carrying two half-redundant representations.

**Severity:** High — FR-9–13 are core (non-deferred) MVP capabilities built by the same AD-4 contract; this is very likely to bite during normal parallel implementation, not just hypothetically.

**Suggested fix:** Tighten AD-4 to name the concrete return type(s): e.g. "`PredictionEngine::predict` returns a `Prediction` companion type (position, bearing, elevation, ETA) — never mutates or re-wraps `NormalizedAircraft`. `app/` is responsible for joining `Prediction` to its matching `NormalizedAircraft` by ICAO hex when building the UI snapshot." Pin this in the spine, not left to each implementer's taste.

---

## Finding 5 — `ProviderError` is implied to cover cache errors too, but its variants don't fit SQLite failures

**Units:** Dev A implementing `adapters/cache/sqlite.rs` who reuses `ProviderError` for cache failures (reading the Consistency Conventions table's parenthetical "AD-6-style: one error shape, not one per adapter" as instruction to reuse the *same* enum) vs. Dev B implementing `app/`'s central error-handling, who assumes `ProviderError` is provider(HTTP)-specific — as its own variant names (`Unavailable`, `RateLimited`, `MalformedResponse`) suggest — and writes a `match` that only handles `ProviderError` from `adapters/providers/*`, with cache failures expected to arrive as a separate `CacheError`/`anyhow::Error`.

**Divergence:** The Consistency Conventions row defines `ProviderError` under "Data & formats," in a sentence about *adapter* errors generally, and cross-references AD-6 by name ("AD-6-style") even though AD-6 itself never mentions an error enum. This reads as ambiguous invitation for either "reuse `ProviderError` everywhere including cache" or "cache gets its own error type, `ProviderError` is provider-specific." `RateLimited` has no sensible meaning for a local SQLite failure, so which reading wins changes whether `app/`'s uniform error-handling code compiles against one adapter or breaks on the other.

**Severity:** Medium.

**Suggested fix:** Resolve this inside AD-6 itself (not a parenthetical in the Consistency table): either add a DB-appropriate variant to a shared error enum, or explicitly define a separate `CacheError` and state that `app/` handles the two error types independently.

---

## Finding 6 — AD-1's "adapters never depend on each other" doesn't say whether a shared adapter-local helper module is allowed, so unit-conversion logic can silently diverge between providers

**Units:** Dev A on `adapters/providers/adsb_exchange.rs` vs. Dev B on `adapters/providers/opensky.rs`, both converting raw API fields (knots, feet, squawk codes) into `NormalizedAircraft`'s canonical units.

**Divergence:** AD-1 says "`adapters/*` depend on `domain/` and `ports/`, never on each other." It's unclear whether a shared `adapters/providers/support.rs` (unit-conversion helpers used by both provider files) counts as "another adapter" that the rule forbids depending on, or whether it's a shared non-adapter utility exempt from the rule. Dev A, reading the rule strictly, avoids creating any shared file and inlines conversion math locally. Dev B does the same independently. Both comply with AD-1's letter (no adapter depends on another adapter), but the two inline conversions can drift (e.g. one rounds altitude to the nearest 25 ft per an API's semantics, the other truncates) producing `NormalizedAircraft` values that are shape-identical but numerically inconsistent depending on which provider sourced them — invisible to AD-4's pure scoring/prediction functions, which just trust the input.

**Severity:** Low–Medium — doesn't break the build, but produces silent, hard-to-trace data-quality drift between providers, which undermines the provider-agnosticism AD-3 is meant to guarantee.

**Suggested fix:** Clarify AD-1 with an explicit carve-out: shared, provider-agnostic conversion/parsing helpers may live in `domain/` (if genuinely provider-independent, e.g. unit math) or a designated `adapters/providers/support.rs` exempted from the "never depend on each other" rule — state which, so it isn't left to each adapter author's own inline duplication.

---

## Summary Table

| # | Units | Severity | Gap type |
| --- | --- | --- | --- |
| 1 | `adapters/cache/sqlite.rs` (FR-19 snapshot) vs. same file (FR-20 track history) | High | Cache port data-shape undefined |
| 2 | `ui/settings.rs` (live config mutation) vs. `adapters/providers/*` (config read once) | High | Config write/propagation ownership unassigned |
| 3 | Search/Filters (FR-16/17) vs. Notifications (FR-18), both "follow app/ui" | Medium | AD-2 scope (aircraft state vs. all state) unqualified |
| 4 | `PredictionEngine` for FR-9–11 vs. FR-12–13 | High | AD-4 return-type shape unpinned |
| 5 | `adapters/cache/sqlite.rs` error handling vs. `app/` central error match | Medium | Error enum scope ambiguous (provider vs. cache) |
| 6 | `adsb_exchange.rs` vs. `opensky.rs` unit-conversion helpers | Low–Medium | AD-1 "never depend on each other" doesn't address shared helpers |
