# Spine Pair Review — FlightScope

## Overall verdict

The DESIGN.md + EXPERIENCE.md pair is a solid fast-path draft: shape fit and inheritance discipline are strong, PRD traceability (verbatim UJ titles, inline FR-N citations, resolved token refs) is better than the illustrative examples demonstrate. The real risk for downstream consumers is component/state coverage gaps on the Settings and Compass View surfaces — both MVP-required — and a missing text-color spec on the confidence badge. None of this blocks starting architecture or story-dev on the Main List / Aircraft Detail flows, but Settings and Compass View need a follow-up pass before their stories get written. Judged against hobby-project stakes, this is adequate-to-strong, not broken.

## 1. Flow coverage — adequate

Checked: all three PRD UJs (UJ-1, UJ-2, UJ-3) against EXPERIENCE.md Key Flows for named protagonist, beat structure, climax, and failure path.

### Findings
- **medium** Only UJ-1's protagonist is named ("Billy"); UJ-2 and UJ-3 use generic role descriptors ("a parent," "the kid," "a photographer") with no names — inconsistent with the paired examples, where every flow protagonist across every flow is named (Sarah/Devon/Mara in the shadcn example, Mira in the mobile example). (EXPERIENCE.md, Key Flows). *Fix:* name UJ-2/UJ-3's protagonists for consistency, or note explicitly that PRD personas are intentionally left generic.
- **medium** All three flows are single dense paragraphs rather than the numbered/beat-by-beat structure (`1. 2. 3. … **Climax:**`) both paired examples use. Opening → climax → resolution is compressed into one block per flow. (EXPERIENCE.md, Key Flows). *Fix:* expand UJ-1 and UJ-3 (the flows with more discrete steps) into numbered beats; UJ-2 can likely stay compact as a true zero-click flow.
- **low** None of the three flows has an explicit "Failure:" branch like the exemplars (e.g., "data save fails →…"). UJ-3 has an "Edge case" (low-confidence prediction) but that's a degraded-state branch, not a hard failure. Given FR-8/FR-20 (provider resilience/offline degradation) are core NFRs already covered in State Patterns, tying at least one flow to a failure branch (e.g., "provider drops mid-flow") would close the loop. *Fix:* add a one-line failure branch to UJ-1.

## 2. Token completeness — adequate

Checked: every frontmatter token (colors, typography, rounded, spacing, components) and every `{path.to.token}` / backtick-token reference in DESIGN.md and EXPERIENCE.md prose resolves; light/dark color pairing; contrast targets for load-bearing combos.

### Findings
- **high** `components.confidence-badge` defines `high-color` / `medium-color` / `low-color` fills and a radius, but no on-badge text/foreground color token. The badge is explicitly a color-coded pill paired with a text label (DESIGN.md Do's and Don'ts: "pair every color-coded state... never color alone"), so the absence of a foreground token leaves contrast against three different fills (cyan/amber/red, each with light/dark variants) unspecified. (DESIGN.md frontmatter, `components.confidence-badge`). *Fix:* add foreground token(s) (shared or per-state) with contrast verified against each fill in both themes.
- **medium** `typography.data` / `typography.ui` / `typography.heading` specify `fontFamily`, `fontWeight`, and (for `data`) `letterSpacing`, but no `fontSize` anywhere, and no explanatory note. Contrast with the mobile example (Quill), which explicitly notes "Platform native" when sizes are intentionally omitted. DESIGN.md prose says the Direction Callout uses "the largest `typography.data` instance in the UI," implying a size scale exists but it's never defined in frontmatter. (DESIGN.md frontmatter, `typography`). *Fix:* add `fontSize` per token, or an explicit note that sizes are set per-component and out of scope for the base token.
- **low (self-flagged)** Contrast target is stated as a floor (WCAG AA 4.5:1) in EXPERIENCE.md's Accessibility Floor, but explicitly marked `[ASSUMPTION]`-unverified against the actual hex pairs in DESIGN.md. This is disclosed risk, not a hidden gap — noting only that it's still open. (EXPERIENCE.md, Accessibility Floor).

## 3. Component coverage — thin

Checked: every component name named in either spine has both a DESIGN.md.Components visual spec and an EXPERIENCE.md.Component Patterns behavioral spec.

### Findings
- **high** Settings — an MVP-required surface (IA table marks it "Yes," carries FR-22's full config surface: location, radius, provider, refresh, units, theme, prediction mode) — has zero DESIGN.md component specs (no button/input/toggle/select) and zero EXPERIENCE.md Component Patterns entries. Every other MVP surface has at least one named, specced component; Settings has none. (DESIGN.md Components; EXPERIENCE.md Component Patterns). *Fix:* add minimal form-control specs (input, select, toggle) to DESIGN.md.Components and a Settings-row behavioral entry to EXPERIENCE.md.Component Patterns.
- **high** `compass-rose` has a DESIGN.md visual spec (ring color, marker colors, label font) but no matching EXPERIENCE.md Component Patterns entry — no behavioral spec for how aircraft markers on the Compass View (an MVP surface) are selected, hovered, or opened into Detail. (DESIGN.md `components.compass-rose`; missing from EXPERIENCE.md Component Patterns). *Fix:* add a Compass rose / marker row to Component Patterns.
- **medium** "View switcher" and "Notification toast" appear in EXPERIENCE.md.Component Patterns but have no matching DESIGN.md.Components visual entry (no color/radius/spacing tokens). View switcher is used on every MVP surface as a persistent control, so this gap is higher-impact than Notification toast (v0.2+, explicitly deferred). (EXPERIENCE.md Component Patterns; missing from DESIGN.md Components). *Fix:* add `view-switcher` to DESIGN.md.Components at minimum; Notification toast can wait for its v0.2+ build pass.

## 4. State coverage — thin

Checked: every IA surface has the states it needs (empty, cold-load, error, offline, etc.) covered in EXPERIENCE.md State Patterns.

### Findings
- **medium** State Patterns is a flat bullet list (`State — Treatment`) rather than the `State | Surface | Treatment` table both paired examples use, so which of the four MVP surfaces (Main List, Aircraft Detail, Compass View, Settings) each state applies to is left to inference from prose. (EXPERIENCE.md, State Patterns). *Fix:* convert to a table with an explicit Surface column.
- **medium** Aircraft Detail — an MVP surface — has no dedicated state entry: e.g., what happens if the selected aircraft drops out of the feed while its Detail pane is open (does it show last-known data, mark stale, auto-close?). (EXPERIENCE.md, State Patterns). *Fix:* add an Aircraft Detail state row.
- **low** Settings has no state entry (e.g., invalid custom Detection Radius input, provider connectivity failure at save time). Reasonable trim for hobby-project stakes, but worth a one-line mention since FR-22 settings can fail validation.
- **low** Compass View has no explicit empty-state entry (no aircraft in radius); it likely inherits the Main List's treatment but that inheritance isn't stated.

## 5. Visual reference coverage — clean (no defect)

Checked `.working/` and `imports/` under the doc workspace for orphaned or unlinked mockup/wireframe files. Both directories exist but are empty — no mockups, wireframes, or imports have been supplied yet. This matches the `.memlog.md` record ("No sketches/mockups/imports supplied" → "Fast path... skip creative tools"). Not a defect; nothing to link or orphan at this stage.

## 6. Bloat & overspecification — strong

DESIGN.md and EXPERIENCE.md are both tightly scoped, comparable in length and density to the paired illustrative examples. `[ASSUMPTION]` tags are used to flag genuine open items (font licensing, exact hue, animation timing) rather than as padding. One minor implementation-detail leak — DESIGN.md's Elevation & Depth section specifies "outer box-glow using `accent-amber` at low opacity" — edges toward CSS-level prescription, but it's clearly labeled as an implementation detail and is minor.

## 7. Inheritance discipline — strong

- `sources` frontmatter path (`{project-root}/_bmad-output/planning-artifacts/prds/prd-FlightScope-2026-07-21/prd.md`) resolves to the actual PRD file.
- UJ titles are verbatim from the PRD: "A spotter identifies a plane crossing overhead," "A kid asks 'where's that plane going?' and gets an answer," "A photographer frames the shot before the plane arrives" — all three match §2.3 exactly.
- Glossary terms (Visibility Score, Data Age, Detection Radius, Prediction Confidence, Compass View, Local Cache, Provider) are used consistently and correctly in both files.
- Inline "PRD FR-N" citations throughout EXPERIENCE.md's IA table and Component/State Patterns were spot-checked (FR-1, FR-2, FR-8, FR-10, FR-12, FR-13, FR-18, FR-20, FR-22) and are all accurate — this level of traceability exceeds what the paired illustrative examples do.
- Every EXPERIENCE.md `{colors.X}` / `{components.X}` token reference resolves into DESIGN.md frontmatter; no broken cross-refs found.
- The one inheritance blemish is the `compass-rose` / `view-switcher` component-name mismatch already covered under Component coverage (§3) — component names aren't fully identical-and-mirrored across both files.

## 8. Shape fit — strong

DESIGN.md follows the canonical section order exactly: Brand & Style → Colors → Typography → Layout & Spacing → Elevation & Depth → Shapes → Components → Do's and Don'ts.

EXPERIENCE.md includes all eight required-default sections (Foundation, Information Architecture, Voice and Tone, Component Patterns, State Patterns, Interaction Primitives, Accessibility Floor, Key Flows) in the expected order, plus both triggered sections — and both earn their place rather than being boilerplate:
- **Inspiration & Anti-patterns** directly cites the PRD's Flight Wall inspiration and FR24/gamification non-goals.
- **Responsive & Platform** is justified even for a single-window desktop app by the seven-compositor Wayland target (PRD §6) and the explicit "no compositor-specific visual branching" constraint.

## Mechanical notes

- Both DESIGN.md and EXPERIENCE.md are `status: draft`. Reasonable at this stage, but flag before treating this pair as a locked contract for architecture/story-dev — a status bump (or explicit sign-off note) should precede handoff.
- No broken `{token}` cross-references found in either direction (frontmatter → frontmatter, or EXPERIENCE.md prose → DESIGN.md frontmatter).
- Component naming casing is consistent (kebab-case in frontmatter tokens, Title Case in prose) for the three components with coverage on both sides (List row, Confidence badge, Direction callout).
- No orphaned visual assets — `.working/` and `imports/` are both empty, consistent with the fast-path, no-mockups drafting mode recorded in `.memlog.md`.
- Finding tally: **3 high**, **6 medium**, **4 low** (13 total) across categories 1–4; categories 5–8 carry no findings beyond notes.
