# PRD Quality Review — FlightScope

## Overall verdict

This is a well-built hobby PRD: it has a real thesis (fast, provider-agnostic, local-first spotting — not a FlightRadar24 clone), an MVP scope that follows from that thesis rather than build-order convenience, clean FR/UJ ID hygiene, and honest, explicit deferral of stretch features. The two things that would actually bite a builder later: §10 claims "None outstanding — all resolved during discovery" while two assumptions (FR-7's provider choice, §7's no-telemetry stance) are still tagged "confirm before build" inline — one of which the Assumptions Index then mislabels `(confirmed)` anyway — and the two FRs closest to the product's actual value proposition (FR-2 Visibility Score, FR-12 bearing/elevation guidance) have no quantified formula or accuracy bound anywhere, including the addendum. Neither issue is a rewrite; both are worth fixing before this feeds architecture.

## Decision-readiness — adequate

Most decisions are stated as decisions, not softened into "considerations" — Non-Goals (§5) is direct, FR-2's Out of Scope names a real trade-off (no terrain occlusion modeling), and the single `[NOTE FOR PM]` (§8.2, SDR provider) sits at a genuine tension rather than a safe checkpoint. The gap is a self-contradiction the document doesn't seem to notice.

### Findings
- **high** §10 "no open questions" contradicts two live "confirm before build" flags (§10, §4.3 FR-7, §7) — §10 states "None outstanding — all resolved during discovery," but FR-7's inline tag reads `[ASSUMPTION: ... — confirm before build.]` and §7's Privacy tag reads `[ASSUMPTION: no telemetry/analytics phone-home by default ... — confirm before build.]`. Both are phrased as pending confirmation, not resolved fact, which directly conflicts with §10's blanket claim. *Fix:* either move these two into an actual Open Questions list, or get the confirmation from the user and drop the "confirm before build" language.
- **medium** Assumptions Index marks FR-7 `(confirmed)` while the inline tag says the opposite (§11, §4.3 FR-7) — the index entry appends `*(confirmed)*` to the ADS-B Exchange/OpenSky assumption, but the inline tag it's summarizing explicitly says "confirm before build." One of the two is wrong; a reader skimming only the index would believe this is settled when the FR text says it isn't. *Fix:* reconcile — if the user actually confirmed this during discovery, strip "confirm before build" from FR-7; if not, drop `(confirmed)` from the index.

## Substance over theater — adequate

No innovation theater (Vision explicitly disclaims replacing FlightRadar24 rather than overclaiming novelty) and no NFR boilerplate — §7's performance numbers (cold start <2s, memory <150MB, CPU <5%, 1–5s refresh) are concrete and product-specific, not "must be scalable." Two minor items keep this from "strong."

### Findings
- **low** §2.1 lists 5 JTBD personas but only 3 get a UJ — "Aviation enthusiasts," "Families," "Photographers," "Spotters," and "Travelers / curious people" are listed, but UJ-1–UJ-3 (§2.3) only cover spotter, parent, and photographer. "Aviation enthusiasts" and "Spotters" also read as near-duplicates (both want deep detail-pane info), and none of the five distinctly drives a feature decision the others wouldn't. *Fix:* either collapse to 3 personas that match the UJs, or add a sentence per unmatched persona on what, if anything, it changes about scope.
- **low** §7's "Resource footprint" NFR is redundant with "Performance" above it — "must remain usable on modest hardware given the 'minimal resource usage' goal — see Performance above" restates the preceding bullet's numbers without adding a distinct bound. *Fix:* fold into the Performance bullet or cut.

## Strategic coherence — strong

The thesis is explicit and load-bearing: a glanceable, local-first, provider-agnostic identification tool for people who "look up," deliberately not a dispatcher-grade tracker (§1). MVP scope follows the thesis, not ease-of-build — Map View, Search/Filters, Notifications, and the local-SDR path are all deferred despite some being independently useful, because they don't serve the core "identify fast, point where to look" loop. Success Metrics (§9) are appropriately hobby-scaled per the agreed stakes and validate the thesis directly (trust, actual use, non-abandonment) rather than measuring activity for its own sake — no findings needed here.

## Done-ness clarity — thin

Most FRs carry testable consequences (FR-1, FR-4, FR-6, FR-8, FR-9, FR-20 all have concrete "Consequences (testable)" bullets), and thresholds like the 1–5s refresh range and 60s prediction-confidence cutoff are genuine bounds, not adjectives. But the two FRs closest to the product's actual promise — rank the right plane at the top, and point the user's eyes at it — are the weakest on this dimension, and this is the dimension downstream story work leans on hardest.

### Findings
- **high** FR-2 Visibility Score has no actual formula or weights, in the PRD or the addendum (§4.1 FR-2; addendum "Visible Aircraft Score — inputs") — the FR names six inputs (distance, altitude, bearing, heading-toward-observer, brightness estimate, Data Age) and gives one worked example, but the `[ASSUMPTION: exact scoring weights are tunable constants set by the developer]` defers the actual math with no proposed starting values anywhere in either document. An engineer cannot write a test for "ranks correctly" from this — only for the one example given. *Fix:* add either a first-pass weight formula (even a rough one, since it's developer-tunable) or explicitly note in the addendum that this is architecture's job to originate, not the PRD's — right now it reads as assumed-away rather than deliberately deferred.
- **medium** FR-12 bearing/elevation guidance has no accuracy tolerance (§4.5 FR-12) — the FR gives one example output ("Look Northwest, 38°, Elevation 29°") but never states how accurate that has to be to satisfy the FR. Since this is the mechanism that lets a spotter actually find the plane with their eyes, "close enough" is undefined. *Fix:* add a bound, e.g. "bearing accurate to within N° of true bearing given valid input data."
- **medium** Prediction Confidence only has one defined threshold for a three-tier scale (§4.4 FR-10; addendum "Prediction Engine") — FR-10 states confidence "lowers... once Data Age reaches 60 seconds or more," which defines the High→Medium (or High→degraded) boundary but not where Medium ends and Low begins. *Fix:* add the second threshold, or note it's an implementation-tunable constant the way FR-2's weights are.

## Scope honesty — strong

Non-Goals (§5) does real work rather than restating features as negatives, and deferred features are marked at the section level, not buried — §4.6, §4.7, §4.8 each open with a header-level `[ASSUMPTION: ... v0.2+]` tag rather than letting the reader discover the deferral FR-by-FR. FR-21 (local SDR) is explicitly called out as the feature "that removes the internet dependency entirely" alongside its deferral (§8.2), which is honest de-scoping, not silent omission. Open-items density (10 assumptions, 1 NOTE FOR PM, 0 formal Open Questions) is appropriate for the agreed low-stakes/hobby calibration. The one crack is the same one flagged under Decision-readiness: two assumptions are tagged "confirm before build" but §10 asserts nothing is outstanding — see that section rather than repeating here.

## Downstream usability — strong

The PRD explicitly feeds UX, architecture, and story creation (§0), so this dimension matters. Glossary (§3) terms are used consistently and capitalized consistently across FRs — "Detection Radius," "Visibility Score," "Data Age," "Provider" (as glossary term) all track cleanly. FR IDs run FR-1–FR-22 with no gaps or duplicates; UJ IDs run UJ-1–UJ-3 the same way. Internal cross-references resolve correctly (FR-13 → FR-3, FR-21 → FR-6, §7 Reliability → FR-8). The addendum split is used consistently — every reference to it is by name ("Full trait design... in `addendum.md`"), not a vague "see above."

## Shape fit — strong

Correctly calibrated to a solo hobby project without cutting what still matters: UJs are kept (appropriately, since this is a visual/spotting UX where "where do I look" is the product), but scoped to single-sentence form per §2.3's own explicit note rather than full flow narratives — a good match to stakes. No enterprise-cluster sections (compliance, stakeholder sign-off, ROI) were forced in, and none are missing that this product needs. The addendum split itself is a good shape decision — it keeps the PRD from being padded with architecture-owned material (trait signatures, TOML schema, tech stack) while still preserving it for downstream use.

## Mechanical notes

- **Glossary case drift (low):** "Provider" is capitalized when used as the glossary term (§4.3, §4.9) but appears lowercase in prose elsewhere ("commercial ADS-B API" context in §1, "provider abstraction" in FR-6's own heading). Not confusing in context, but a downstream doc grep for the exact term "Provider" will miss some hits.
- **UJ protagonist naming (low):** UJ-1–UJ-3 use role labels ("A spotter," "A parent," "A photographer") rather than named individuals. Given §2.3's explicit note that these are hobby-scoped single-sentence UJs rather than full narratives, this is a reasonable simplification, not a defect — flagging per the rubric's mechanical checklist, not as something to fix.
- **Assumptions Index roundtrip:** all 10 inline `[ASSUMPTION]` tags have a corresponding §11 index entry and vice versa — full roundtrip, no orphans in either direction. The one content mismatch (FR-7's confirmed/unconfirmed contradiction) is called out above under Decision-readiness rather than here, since it affects the PRD's usefulness, not just its bookkeeping.
- **ID continuity:** FR-1 through FR-22 and UJ-1 through UJ-3 are both contiguous with no gaps or duplicates.
