---
review: web-verification
target: ARCHITECTURE-SPINE.md (FlightScope, architecture-FlightScope-2026-07-21)
reviewer: subagent (live web spot-check, 2026-07-21)
scope: >
  Verify every committed technology decision in the Stack table (and other
  version/naming claims) was actually web-researched rather than asserted
  from training data. Cross-checked against .memlog.md "(version)" entries
  and independently re-verified 3+ claims via live web search / crates.io
  API as of 2026-07-21.
---

# Web-Verification Review — FlightScope Architecture Spine

## Method

1. Read `ARCHITECTURE-SPINE.md` Stack table (lines 102-113) and Consistency
   Conventions row (lines 96-98).
2. Read `.memlog.md` for `(version)`-tagged entries — found exactly **3**:
   eframe/egui (line 10), rusqlite-vs-sqlx (line 11), zbus+geoclue-zbus
   (line 12). No `(version)` entry exists for Rust edition, tokio, reqwest,
   serde, toml, chrono, or tracing.
3. Independently re-verified via `WebSearch`/`WebFetch` and the crates.io
   API (`curl` with a compliant User-Agent, since default requests are
   blocked by crates.io's bot policy) for: eframe/egui, geoclue-zbus, zbus,
   rusqlite, reqwest, toml, tokio, chrono, tracing, and Rust edition
   guidance.

## Per-row verification status

| Stack row | Memlog trail? | Spot-checked now? | Verdict |
| --- | --- | --- | --- |
| Rust 2021 edition | No | Yes | **Stale, unverified** — see High/Medium finding |
| egui / eframe 0.35.x + eframe_template | Yes (line 10) | Yes | Confirmed accurate |
| tokio 1.x | No | Yes | Confirmed accurate (1.53.1 current), but no verification trail existed before this check |
| reqwest 0.12.x | No | Yes | **Wrong** — current major is 0.13.x, see High finding |
| serde/serde_json 1.x | No | Yes | Confirmed accurate, no prior trail |
| toml current major | No | Yes | Confirmed accurate (1.1.3), phrasing ages fine |
| rusqlite current major | Yes (line 11) — but only the *rusqlite-vs-sqlx reasoning*, not a version check | Yes | Reasoning confirmed sound; version phrasing imprecise but low-stakes |
| zbus + geoclue-zbus | Yes (line 12) | Yes | **Verification claim is false for geoclue-zbus** — see Critical finding |
| chrono [ASSUMPTION] | No — self-flagged, not verified | Yes | Confirmed reasonable/current; self-flag was honest |
| tracing [ASSUMPTION] | No — self-flagged, not verified | Yes | Confirmed reasonable/current; self-flag was honest |

## Findings

### CRITICAL — geoclue-zbus is not "actively maintained"; memlog verification claim is false

- **Location:** `ARCHITECTURE-SPINE.md` line 111 (Stack table, `zbus + geoclue-zbus` row); `.memlog.md` line 12.
- **Memlog claims:** *"Verified web: zbus (pure-Rust D-Bus, no C bindings) + geoclue-zbus crate exist and are actively maintained (May 2026) for Geoclue2 integration."*
- **What the crates.io API actually shows** (`GET /api/v1/crates/geoclue-zbus`, checked live):
  - `newest_version` / `max_stable_version`: **0.2.2**
  - `created_at` **and** `updated_at`: both **2022-01-29** — the crate-level `updated_at` timestamp has not moved since creation, meaning nothing has shipped in over 4 years.
  - Only 4 versions ever published, all in Jan 2022.
  - Lifetime downloads: 8,318. Recent (90-day) downloads: **27**.
  - Its own dependency manifest pins `zbus = "^2"` — but zbus itself is independently confirmed at major version **5** (5.18.0, released 2026-07-17, ~6.4M downloads/month, 98 contributors) — so geoclue-zbus is stuck two major versions behind its only dependency.
- **The memlog conflates two separate claims into one true-sounding sentence.** zbus (the D-Bus library) genuinely is pure-Rust and actively maintained — that half is correct. geoclue-zbus (the actual crate the spine commits to using for the Geoclue location adapter, AD-3) is not maintained by any reasonable definition, and the "(May 2026)" date attached to the claim appears fabricated — no activity of any kind exists near that date.
- **Why this matters:** this is a load-bearing, structural choice — the spine names `geoclue.rs` as a specific driven adapter (line 29, line 121) built on this crate. Building a v1 feature on a 4-year-abandoned wrapper with 27 recent downloads is a real risk (may not compile against current zbus without patching, no upstream fixes if Geoclue's D-Bus API shifts).
- **Suggested fix:** Before committing to this adapter, either (a) verify geoclue-zbus actually still builds/works against a current zbus and accept the risk explicitly with a fallback plan, (b) look for an actively maintained alternative wrapper, or (c) talk to Geoclue directly over `zbus` (which *is* well maintained) instead of depending on the abandoned wrapper crate. At minimum, correct the memlog/spine language from "actively maintained" to something accurate, and flag this as a real open risk rather than a settled decision.

### HIGH — reqwest version pin is stale and was never verified

- **Location:** `ARCHITECTURE-SPINE.md` line 108, Stack table: `reqwest | 0.12.x, HTTP client for provider adapters`.
- **No `.memlog.md` entry exists for reqwest at all** — it wasn't part of the 3 recorded `(version)` verifications, so this looks asserted from training data.
- **Live check:** crates.io shows reqwest's current `newest_version`/`max_stable_version` is **0.13.4** (crate `updated_at`: 2026-05-25 — roughly two months before this spine was drafted). The spine's "0.12.x" is one major behind current.
- **Suggested fix:** Update to "0.13.x" or soften to "current major" (as the `toml`/`rusqlite` rows already do) so the claim doesn't silently rot the next time reqwest bumps a major.

### MEDIUM — Rust edition pinned to 2021 with no verification trail, and it may already be behind best practice

- **Location:** `ARCHITECTURE-SPINE.md` line 104: `Rust | 2021 edition (stable toolchain)`.
- No memlog entry checks this. Rust's 2024 edition stabilized in Rust 1.85 (Feb 2025) — over a year before this spine was drafted — and is generally recommended for new/greenfield projects when there are no legacy-dependency constraints (which is exactly FlightScope's situation: no existing code, PRD confirms greenfield). `cargo new` on a current toolchain now defaults to edition 2024.
- This isn't necessarily *wrong* — 2021 remains a valid, supported choice — but it reads as an asserted default rather than a checked one, for a project that has no reason not to start on the current edition.
- **Suggested fix:** Either verify and consciously justify staying on 2021 (e.g., an editor/tooling constraint), or switch to 2024 edition since this is greenfield with zero legacy pull.

### MEDIUM — tokio, serde/serde_json, toml rows: correct but asserted, no verification trail

- **Location:** `ARCHITECTURE-SPINE.md` lines 106, 108 (serde), 109.
- All three spot-checked as accurate/current (tokio 1.53.1, serde still 1.x, toml 1.1.3), and these are long-lived, extremely stable major versions so the practical risk is low. But per the review's own bar ("was real verification attempted for load-bearing claims"), none of these have a memlog trail — they were asserted, not checked, and just happened to be correct. Worth noting so the pattern (asserting stack rows without recording verification) doesn't repeat on a future, less-stable pick.

### LOW — chrono / tracing: honestly self-flagged, spot-check confirms both are reasonable

- **Location:** `ARCHITECTURE-SPINE.md` lines 97-98 (Consistency Conventions) and lines 112-113 (Stack table).
- Both are explicitly tagged `[ASSUMPTION: ... confirm or swap]` in the spine itself — this is the honest, correct behavior (flag-for-review rather than silently assert), exactly matching what the review was asked to check for. No memlog `(version)` entry exists for either, consistent with them being flagged rather than settled.
- Live spot-check: `chrono` crate `updated_at` 2026-06-04, `tracing` crate `updated_at` 2025-12-18 — both actively maintained, both remain the de facto standard choices for their purpose in the current Rust ecosystem. The assumptions hold up.
- **Suggested fix:** None needed beyond the spine's own existing instruction to confirm during user reconciliation — this row is working as designed.

### LOW — rusqlite "current major" version imprecision

- **Location:** `ARCHITECTURE-SPINE.md` line 110.
- The memlog verification (line 11) covers the *reasoning* for rusqlite-over-sqlx (confirmed sound by independent search: sync access fits a single-user desktop app, sqlx's async/multi-DB surface is unused overhead here — this is a defensible, community-consistent take). It does not include an actual version lookup. Live check: rusqlite is currently 0.40.1 (still pre-1.0, so "current major" is a slightly loose phrase, but it's written that way precisely to avoid rotting, so it's not really wrong).
- **Suggested fix:** None required — flagged only for completeness.

## Summary

Of 10 Stack-table claims, only 3 have any recorded verification trail in the memlog, and one of those three (geoclue-zbus) is factually contradicted by live crates.io data — the crate has been dormant since January 2022 and is not "actively maintained." reqwest's version pin is already one major stale with zero verification trail. The two self-tagged `[ASSUMPTION]` rows (chrono, tracing) are the one part of the document behaving exactly as intended — honestly flagged rather than silently asserted, and both hold up under spot-check.

**Bottom line:** the verification *process* mostly worked where it was applied, but it wasn't applied consistently across the table, and the one adapter-defining claim it was applied to (geoclue-zbus) turned out to be wrong in a way that matters architecturally.
