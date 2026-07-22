---
title: Architecture Spine Review — FlightScope
target: ../ARCHITECTURE-SPINE.md
type: good-spine-checklist review
created: 2026-07-21
---

# Review: ARCHITECTURE-SPINE.md against the good-spine checklist

**Context applied:** solo hobby project, GitHub-published, low stakes, explicitly logged as "not very important" in `.memlog.md` line 9. Findings below are calibrated to that — hobby-appropriate brevity is not penalized, but MVP-required capabilities and the operational envelope are still held to a real bar per the task instructions.

**Overall:** the spine is well-constructed — all 7 ADs are genuine, re-derivable divergence points (not padding), the mermaid diagram is valid, the Capability→Architecture Map covers every MVP-scope FR from PRD §8.1, and the Deferred section is correctly scoped (nothing in it should have been an AD). The real gaps are: (1) a systemically under-verified/vague Stack table, (2) two real cross-cutting orchestration questions the spine is silent on — multi-source fallback ownership (FR-4/FR-8) and the aggregate offline/stale signal the UX spine requires across three surfaces — and (3) one silent dimension (testing strategy).

---

## 1. Fixes the real divergence points for the level below (epics) — misses none

**Mostly yes, with two real misses.**

The seven ADs correctly anchor the divergence points a Rust hexagonal desktop app actually has: module dependency direction, state ownership, provider extensibility, domain purity, the async/render boundary, cache access, and config parsing. These map cleanly onto what epic-level work will need to not reinvent differently per epic.

Two gaps found by tracing PRD FRs through to "who owns this decision":

- **[HIGH] Multi-source fallback orchestration is unowned.** FR-4 requires location sourcing to fall back through four sources (user coords → Geoclue → GPSD → manual pin) "without requiring a restart" (PRD lines 86–90). FR-8 requires provider failure to fail over to "the Local Cache and/or another configured Provider" (PRD lines 107–112). The spine defines `LocationSource` and `AircraftProvider` as ports with multiple adapters (ARCHITECTURE-SPINE.md lines 28–30, 121–124) but never states **where the fallback/retry decision logic lives** — inside each adapter (chained), or orchestrated once by `app/`. The Design Paradigm prose ("app/ ... orchestrates ports into domain," line 31) gestures at this but it isn't a Rule any AD enforces, so it isn't binding. Two epics (one for location, one for provider resilience) could independently invent different patterns — e.g., one epic builds adapter-internal chaining, the other builds app/-level orchestration — and nothing in the spine would flag the inconsistency.
  - *Suggested fix:* add an AD (or extend AD-2) stating explicitly that `app/` owns all source-fallback decisions — ports return `Unavailable`/`RateLimited`-shaped errors, `app/` decides what to try next — so no adapter ever reaches for a sibling adapter.

- **[HIGH] The aggregate offline/stale signal has no home.** EXPERIENCE.md's State Patterns table (line 55) requires a *persistent, surface-wide* "stale/offline-degraded" banner on Main List, Compass View, **and** Aircraft Detail simultaneously, driven by "no Provider is reachable" — i.e., a single source of truth, not a per-row computation. The spine only defines per-aircraft freshness primitives (`Data Age`, `ProviderError` enum — Consistency Conventions, line 97) and never defines an app-wide "data source health" concept that all three UI surfaces would read from. Without this, three independently-built views could each derive "are we offline" differently (e.g., Main List checks whether *any* row's Data Age crossed a threshold, Compass View checks whether the last provider poll errored) and disagree with each other — the exact "two units diverge" failure mode this checklist is testing for.
  - *Suggested fix:* add a field/AD note that `app/`'s state snapshot carries one `DataSourceStatus { Live | Stale | Offline }` (or similar) value, and all three UI surfaces render their banner from that single value, never from local inference.

## 2. Every AD's Rule is enforceable and actually prevents its stated divergence

**Pass — all 7 ADs survive the re-derivation test.** For each, two independently-built units really could diverge without the rule, and the rule as written would catch it in review/compile:

| AD | Re-derived divergence without the rule | Enforceable? |
|---|---|---|
| AD-1 (dependency direction) | UI or an adapter importing a provider's raw response type directly for convenience | Yes — module/crate visibility + code review |
| AD-2 (single mutable state owner) | Two providers racing to mutate a shared aircraft list | Yes — no adapter holds a mutable state handle |
| AD-3 (provider port sole extension point) | UI/domain code branching on `if provider == AdsbExchange` | Yes — grep-able, no provider-identity code outside its adapter |
| AD-4 (pure domain functions) | Ranking logic re-implemented slightly differently inside a provider adapter or the UI layer | Yes — fixed function signature, testable in isolation |
| AD-5 (async never blocks render) | A provider network stall freezing `egui`'s frame loop | Yes — "never `.await`s a network call directly" is a concrete, checkable constraint even though the hand-off mechanism (channel vs shared state) is deliberately left open — that flexibility is scoped correctly, not vague |
| AD-6 (cache only via port) | A provider or UI writing/reading SQLite directly, duplicating schema assumptions | Yes — single call site enforced by port boundary |
| AD-7 (config parsed once) | Two components independently re-parsing TOML and drifting on defaults | Yes, for the **read** path (see Finding in §6 below re: the write/live-reload path it doesn't cover) |

No AD in this spine is padding — none merely restates "be consistent" without a concrete, checkable rule.

## 3. Nothing under Deferred could let two units diverge

**Pass.** Walked all 8 Deferred items:

- Visibility Score weights, Prediction Advanced/Future modes, `dump1090` provider, Map/Search/Notifications, exact widget layout, async runtime flavor, photo source — none of these are being built by more than one unit concurrently under this spine's MVP scope, and each explicitly names the AD that already constrains its *shape* if/when built (AD-3, AD-4, AD-1). Correctly deferred.
- Provider adapter rate-limit/backoff strategy — correctly deferred *for the retry mechanics inside a single adapter*, since `ProviderError::RateLimited` is the shared shape `app/` reacts to (Consistency Conventions, line 97). This item's deferral is fine on its own; it's the *escalation decision* (when does `app/` give up on a provider and fail over) that's missing — but that gap is really the same issue as Finding [HIGH] in §1 (fallback orchestration unowned), not a misplaced Deferred entry.

## 4. Named tech is verified-current

**[HIGH] Fails on both sub-checks (vague versions, and missing memlog verification) for the majority of the Stack table.**

Cross-checking Stack table (lines 102–113) against `.memlog.md` (lines 10–12, 23):

| Stack row | Version present & specific? | Memlog verification entry? |
|---|---|---|
| Rust 2021 edition | N/A (toolchain, not versioned crate) | No — edition currency never checked; Rust 2024 edition has existed for well over a year as of this review's date (2026-07-21) and no note explains why 2021 was kept |
| egui/eframe 0.35.x | Yes | **Yes** — memlog line 10, matches |
| tokio 1.x | Present but coarse (major-only) | **No** — no memlog entry |
| reqwest 0.12.x | Yes | **No** — no memlog entry |
| serde/serde_json 1.x | Present but coarse | **No** — no memlog entry |
| toml "current major" | **No** — no digits at all | **No** — no memlog entry |
| rusqlite "current major" | **No** — no digits at all | Partial — memlog line 11 verifies the *architectural choice* (rusqlite over sqlx), not a version number |
| zbus + geoclue-zbus "current majors" | **No** — no digits at all | Partial — memlog line 12 verifies existence/maintenance, not a version number |
| chrono | **No** — explicitly unversioned, `[ASSUMPTION]`-tagged | Self-disclosed only (memlog line 23 notes it as an unresolved assumption) |
| tracing | **No** — explicitly unversioned, `[ASSUMPTION]`-tagged | Self-disclosed only (memlog line 23) |

Only 1 of 10 rows (egui/eframe) cleanly passes both sub-checks. Three rows (`toml`, `rusqlite`, `zbus`/`geoclue-zbus`) use the literal string "current major(s)" instead of an actual version number — this is exactly the vague pattern the checklist calls out. Three more (`tokio`, `reqwest`, `serde`) have numbers but no recorded verification that those numbers are actually current. `chrono`/`tracing` are honestly flagged as assumptions, which is good practice, but that doesn't substitute for eventually pinning them.

- *Suggested fix:* before this spine leaves draft status, run the same web-verification pass already done for egui/eframe/rusqlite/zbus against tokio, reqwest, serde, toml, chrono, and tracing, and replace every "current major(s)" with an actual pinned version (e.g. `rusqlite 0.32.x`), logging each check in `.memlog.md` the same way the first three were logged.

## 5. Covers the driving spec's MVP-scope FRs (PRD §8.1)

**Pass — full coverage, no gaps.**

PRD §8.1 In Scope FR set: FR-1–FR-5, FR-6, FR-7, FR-9–FR-13, FR-19, FR-20, FR-22 (FR-8 is implied MVP by its placement in the same §4.3 feature area as FR-6/FR-7, and PRD §8.2 never lists it as deferred). Spine frontmatter `binds:` (line 11) lists exactly this set plus FR-8, and every one of them appears in the Capability → Architecture Map (lines 136–144):

- FR-1–3 → `app/`, `ui/main_list.rs`, `ui/detail.rs` (AD-2, AD-4)
- FR-4–5 → `adapters/location/*`, `config.rs` (AD-7)
- FR-6–8 → `ports/AircraftProvider`, `adapters/providers/*` (AD-1, AD-3)
- FR-9–11 → `domain/PredictionEngine` (AD-4)
- FR-12–13 → `domain/`, `ui/detail.rs`, `ui/compass.rs` (AD-4)
- FR-19–20 → `ports/Cache`, `adapters/cache/sqlite.rs` (AD-6)
- FR-22 → `config.rs`, `ui/settings.rs` (AD-7)

No MVP-scope FR is missing from the map. (The v0.2+ FRs, FR-14–18/21, are correctly left out of the map and addressed in Deferred instead.)

## 6. Every dimension this altitude owns is decided, deferred, or an open question

**Mostly pass — one silent dimension found, plus one partial-coverage gap.**

Covered explicitly: module/dependency structure, state ownership, extension points, domain purity, concurrency/async boundary, persistence access, config parsing, naming/data conventions, tech stack, and — the one this checklist specifically flags — the **operational/environmental envelope**. The "Deployment & Environments" section (lines 130–132) is genuinely substantive for a hobby-scale app: it correctly states there's no backend/staging-prod split, names the actual "production environment" (the user's own desktop across 7 compositors), addresses distribution (Flatpak/AppImage/native packages), explicitly says no CI/CD is architecturally required (with room to add one), and states the no-telemetry/local-only logging posture. This is not a silent dimension — it's proportionate to the stated hobby scope and should not be penalized for brevity.

Two remaining gaps:

- **[MEDIUM] Testing strategy is entirely silent** — not decided, not deferred, not flagged as an open question anywhere in the document. This is notable because AD-4 explicitly motivates domain purity partly *for* testability ("callable identically from tests, UI, or a future headless mode" — line 72), i.e. the spine gestures at testing being a first-class concern without ever stating a test framework, coverage expectation, or even "testing strategy: deferred, out of scope for a hobby project." For a public GitHub repo this is a reasonable thing to explicitly wave off rather than silently omit.
  - *Suggested fix:* add a one-line Deferred entry, e.g. "Test framework/coverage strategy — left to standard `cargo test` + `#[test]` on `domain/` functions (trivial given AD-4 purity); no CI gate required for a hobby project."

- **[LOW] Cache schema evolution/migration strategy is unaddressed.** AD-6 (lines 80–84) fixes *access* (only through the `Cache` port) but says nothing about how the SQLite schema is versioned or migrated if it changes across builds. Low severity because v1 is a single fixed schema and this genuinely may never come up before a rewrite, but a one-line Deferred note would close the loop.

## 7. No placeholders, no empty/invalid mermaid diagrams, no vague unenforceable Rules

**Pass.** The single mermaid diagram (lines 36–48) is syntactically valid `graph LR` with properly quoted node labels and valid dotted-edge syntax (`-.implements.->`) — it renders. No AD Rule uses vague language like "should be modular" or "follow best practices" — every Rule names concrete modules/types and a concrete prevented failure mode. The `[ASSUMPTION: ...]` tags (chrono, tracing, lines 97–98, 112–113) are not placeholders in the prohibited sense — they're substantive proposed values with an explicit flag for confirmation, which is the correct convention for a `status: draft` document, not a gap masquerading as content. The lint pass already run (`.memlog.md` line 24) correctly identified and dismissed the `{project-root}` frontmatter tokens as a false-positive convention rather than a real placeholder.

---

## Summary of Findings

| # | Severity | Finding | Location |
|---|---|---|---|
| 1 | HIGH | Multi-source fallback orchestration (location FR-4, provider FR-8) has no owning AD | ARCHITECTURE-SPINE.md lines 28–30, 31, 121–124, 139–140; prd.md lines 86–90, 107–112 |
| 2 | HIGH | No app-wide "data source health" signal for the offline/stale banner EXPERIENCE.md requires across 3 surfaces | ARCHITECTURE-SPINE.md lines 56–60, 80–84, 97; EXPERIENCE.md line 55 |
| 3 | HIGH | Stack table: 8 of 10 rows have vague version numbers and/or no recorded memlog verification | ARCHITECTURE-SPINE.md lines 102–113; .memlog.md lines 10–12, 23 |
| 4 | MEDIUM | AD-7 covers config read-once but not the write-back/live-reload path implied by UX's immediate-save Settings pattern | ARCHITECTURE-SPINE.md lines 86–90; EXPERIENCE.md line 46 |
| 5 | MEDIUM | Testing strategy dimension entirely silent (not decided/deferred/open question) | ARCHITECTURE-SPINE.md (whole doc); AD-4 line 72 |
| 6 | LOW | Cache schema migration/versioning strategy unaddressed | ARCHITECTURE-SPINE.md lines 80–84 |
| 7 | LOW | Rust edition (2021) pinned without currency check; 2024 edition has been available over a year | ARCHITECTURE-SPINE.md line 104 |
