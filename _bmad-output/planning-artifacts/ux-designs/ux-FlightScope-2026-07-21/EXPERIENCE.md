---
name: FlightScope
status: final
sources:
  - "{project-root}/_bmad-output/planning-artifacts/prds/prd-FlightScope-2026-07-21/prd.md"
created: 2026-07-21
updated: 2026-07-21
---

# FlightScope — Experience Spine

## Foundation

Native Linux desktop application, Wayland-first (GNOME, KDE Plasma, Hyprland, Sway, COSMIC, River, Niri — per PRD §6), no X11-specific dependencies. Single-surface desktop app — not multi-device, not responsive-web. No existing UI system named; `[ASSUMPTION: built on egui/eframe per the PRD addendum's proposed stack — an immediate-mode Rust GUI toolkit with no default design language, so this spine and `DESIGN.md` define the visual/behavioral system from scratch rather than inheriting one.]` `DESIGN.md` is the visual identity reference; this spine is the behavioral one.

Mouse/keyboard-driven (desktop), not touch-first — interaction primitives below assume click/hover/keyboard, not tap gestures, despite some visual language ("compass," "AR-style") being phone-app-coded in the source material.

## Information Architecture

| Surface | Reached from | Purpose | MVP? |
|---|---|---|---|
| Main List | App launch (default) | Nearby aircraft ranked by Visibility Score — the core "what is that plane" answer (PRD FR-1, FR-2) | Yes |
| Aircraft Detail | Select a row on any surface | Full readout: registration, type, operator, route, kinematics, Data Age (PRD FR-3) | Yes |
| Compass View | Tab/switch from Main List | Bearing-plotted view of nearby aircraft (PRD FR-13) | Yes |
| Settings | Persistent entry point (header icon) | Location, radius, provider, refresh, units, theme, prediction mode (PRD FR-22) | Yes |
| AR-style Sky View | Tab/switch from Main List *(deferred)* | Camera-free directional sky view (PRD FR-14) | v0.2+ |
| Map View | Tab/switch from Main List *(deferred)* | OSM map with tracks and predicted path (PRD FR-15) | v0.2+ |
| Search & Filters *(deferred)* | Overlay/panel from Main List | Find a specific aircraft, hide categories (PRD FR-16, FR-17) | v0.2+ |
| Notification Toast *(deferred)* | System-triggered — not user-navigated | Transient alert when an "interesting aircraft" match appears (PRD FR-18) | v0.2+ |

Main List, Compass View, and (once built) AR/Map View are sibling "look at nearby aircraft" surfaces — same data, different projection — reachable via a persistent view switcher, not buried in a menu. Aircraft Detail overlays from any of them without losing place (a modal/side-panel, not a navigation stack push). Settings is a utility surface, deliberately not journey-gated — nothing in the PRD's user journeys routes through it, which is expected for a preferences screen. Notification Toast isn't a navigable surface at all — it's a transient overlay, listed here for FR-coverage completeness (see Component Patterns).

**Visual references:** [Main List](mockups/key-main-list.html) · [Aircraft Detail](mockups/key-aircraft-detail.html) · [Compass View](mockups/key-compass-view.html) — illustrative HTML mocks, dark mode, built from `DESIGN.md` tokens. Settings and the deferred surfaces (AR-style, Map, Search & Filters, Notification Toast) have no mock yet — built from the spine tables alone. As with everything in this pair: **the spines win on conflict** with any mock, wireframe, or import.

## Voice and Tone

Technical and terse — the departures-board register (`DESIGN.md` Brand & Style), not conversational. Status words read like real departure-board vocabulary: **EN ROUTE**, **LANDING**, **DEPARTED**, not "Currently flying!" Numbers and units are never rounded into vague language ("about 12 miles") — FlightScope's whole premise is precision fast enough to be useful before the plane's gone. No empty-state cheerfulness ("No planes yet! 🛫") — an empty Main List reads factually: "No aircraft within {radius}." `[ASSUMPTION: exact empty-state copy not specified — tone direction is confirmed by the no-gamification brand stance, wording is a placeholder.]`

## Component Patterns

- **List row** (`{components.list-row}`) — click selects and opens Aircraft Detail; does not navigate away from the list (side panel or overlay, list stays visible/scrollable behind it). Re-sorts live as Visibility Score changes (PRD FR-1) — see State Patterns for how re-sorting itself is *not* jarring.
- **Confidence badge** (`{components.confidence-badge}`) — always icon/text + color, per `DESIGN.md` Do's and Don'ts; appears on any row/detail showing a predicted (not raw) position.
- **Direction callout** (`{components.direction-callout}`) — present on Aircraft Detail and as a persistent "currently top-ranked aircraft" callout on Main List, since PRD FR-12 is the feature that actually gets a user's eyes on the plane.
- **View switcher** (`{components.view-switcher}`) — persistent, always-visible control (not a hamburger menu) between Main List / Compass / (later) AR / Map — these are peer views of the same data, switching should be a single click.
- **Compass rose** (`{components.compass-rose}`) — aircraft markers are click-selectable, same as a list row: click opens Aircraft Detail. Hover shows callsign + distance inline near the marker (consistent with the List row's hover behavior — see Interaction Primitives). The top-ranked aircraft's marker uses `accent-cyan` (the "selected/tracking" color) by default even with no explicit click, so the Compass View and Main List always agree on which aircraft is currently "the one."
- **Settings control** (`{components.settings-control}`) — each row is label + control (toggle, select, or numeric input), inline-editable, saved immediately on change — no separate "Save" button/step, consistent with a glanceable, low-ceremony tool. `[ASSUMPTION: immediate-save vs explicit-save wasn't specified — immediate-save chosen as the lower-friction default for a solo hobby app; flag if a confirmation step is wanted for anything destructive, e.g. changing Provider mid-session.]`
- **Notification toast** *(deferred, v0.2+)* — system-triggered, non-modal, auto-dismissing; clicking it should jump straight to that aircraft's Detail rather than just acknowledging the alert. `[ASSUMPTION: dismiss timing and click-through behavior are proposed, not specified — revisit when FR-18 actually gets built.]`

## State Patterns

| State | Surface(s) | Treatment |
|---|---|---|
| Loading (cold start) | Main List, Compass View | Brief skeleton-row placeholders in `{colors.surface-raised}`, no spinner-and-logo splash; PRD §7 targets <2s cold start, so a heavy loading state would be more noticeable than the load itself. |
| Live refresh | Main List, Compass View, Aircraft Detail | Rows/markers update in place; a re-sort due to Visibility Score changes animates position (short ease, not instant snap) so the user's eye doesn't lose the aircraft it was tracking. `[ASSUMPTION: animation duration/easing not specified — direction (animate, don't snap) is a UX decision, exact timing is implementation detail.]` |
| Stale/offline-degraded | Main List, Compass View, Aircraft Detail | (PRD FR-8, FR-20) Serving from Local Cache because no Provider is reachable — the whole surface takes a visible "stale" treatment (persistent banner + `{colors.ink-secondary}`-dimmed data) rather than silently showing old data as if live. Must never read as "crashing or blanking," but must not lie about freshness either. |
| Low-confidence prediction | Main List, Aircraft Detail, Compass View | (PRD FR-10) Confidence badge drops through cyan → amber → red as Data Age crosses the 60s/180s thresholds; the underlying number keeps displaying (never hidden), just visibly less trustworthy. |
| Empty (no aircraft in radius) | Main List | Factual, no illustration-heavy empty state (see Voice and Tone); one-line message + the current Detection Radius so the user knows what to widen. |
| Empty (no aircraft in radius) | Compass View | Inherits Main List's empty-state treatment (same message, rendered as the compass rose with no markers rather than a separate illustration). |
| Selected aircraft drops from feed | Aircraft Detail | The pane stays open showing last-known data, takes the same stale-treatment dimming as above (not a special case), and its Confidence badge falls to Low rather than the pane auto-closing — closing would lose the user's place mid-lookup. `[ASSUMPTION: newly specified during reviewer pass — not explicitly discovered with the user; confirm before build.]` |
| Invalid input / save failure | Settings | Inline error text under the offending `{components.settings-control}` row in `{colors.accent-red}`; the rest of the form stays editable (no full-form block). Reasonable hobby-project default, not deeply specified. |

## Interaction Primitives

- **Select** — single click on a row/marker opens Detail. No double-click, no long-press (desktop, not touch).
- **Hover** — secondary metadata (e.g. full timestamp) may appear on hover, since desktop affords it — mobile-style "everything visible at once" isn't required here. `[ASSUMPTION: which fields are hover-revealed vs always-visible not specified — flagged for a follow-up pass, not blocking.]`
- **Keyboard** — arrow keys move selection through the list; a dedicated shortcut opens Search (once built, v0.2+). Full keyboard map is an open item, not required for MVP.
- **View switch** — single click/keypress between Main List / Compass / (later) AR / Map.

## Accessibility Floor

- Every color-coded state (confidence badges, stale banner, alerts) pairs with text or an icon — never color alone (inherited from `DESIGN.md` Do's and Don'ts; this is the behavioral enforcement of that visual rule).
- Dark (`{colors.surface-base}`/`{colors.ink-primary}`) and light (`{colors.surface-base-light}`/`{colors.ink-primary-light}`) pairs are both authored for target contrast — `[ASSUMPTION: WCAG AA (4.5:1 body text) targeted as a reasonable default for a hobby project; not independently verified against the exact hex pairs in DESIGN.md this session — check before build.]`
- Keyboard navigability is a floor, not a stretch (see Interaction Primitives) — this is a desktop app with no forced touch/mouse-only interaction.
- Text scales with OS-level font size settings where the toolkit allows; no hard-coded pixel font sizes for body/UI text (`typography.data` numeric displays are the one place fixed-width matters more than user scaling, and even there should respect a minimum scale factor).

## Inspiration & Anti-patterns

- **Inspiration:** The Flight Wall (LED-matrix wall display, live flight info as planes pass overhead) — direct visual/tonal reference, see `DESIGN.md` Brand & Style.
- **Anti-pattern:** FlightRadar24 and general flight-tracker web dashboards — `[ASSUMPTION: user said FlightScope "can emulate" FR24 too, meaning visual borrowing is fine, not that FR24's dispatcher-dense, ad-supported, everything-on-one-screen layout is the model — FlightScope stays glanceable/single-aircraft-focused per PRD Non-Goals ("not a full FlightRadar24 replacement"). Flagged for confirmation since "can emulate them" was brief.]`
- **Anti-pattern:** gamification/streak-app patterns (badges-for-engagement, notification nagging) — explicitly ruled out by the PRD's hobby/no-growth-expectation framing and this spine's Voice and Tone.

## Responsive & Platform

Single desktop window, resizable — not a fixed-size widget. `[ASSUMPTION: minimum window size and behavior at very small/very large windows not specified — flag as an open item for whoever builds the egui layout; not product-blocking for this spine.]` No mobile/tablet target (PRD §6, Linux-only v1). Must render correctly across the seven listed Wayland compositors with no compositor-specific visual branching — the design system uses only standard toolkit theming, no compositor-detection logic.

## Key Flows

- **UJ-1. A spotter identifies a plane crossing overhead.** *(mirrors PRD UJ-1)* Billy hears a plane, opens FlightScope to the Main List (already the default view). The top row — highest Visibility Score — shows callsign, type, and airline in `{typography.data}`/`{colors.accent-amber}`. He doesn't even need to click: the persistent Direction Callout already reads "Look Northwest, 38°, Elevation 29°." **Climax:** he looks northwest, spots it, matches it to the type shown. **Resolution:** list keeps updating in the background; he can glance again anytime.
- **UJ-2. A kid asks "where's that plane going?" and gets an answer.** *(mirrors PRD UJ-2)* Dana, a parent, glances at Main List — no interaction needed beyond looking, since route (origin → destination) is in the row's secondary line by default, not hidden behind a click. **Climax:** Dana reads the route aloud before the plane's out of earshot. **Resolution:** no further action; this is a zero-click flow by design. `[ASSUMPTION: protagonist named "Dana" for consistency with UJ-1/UJ-3 — not specified by the user.]`
- **UJ-3. A photographer frames the shot before the plane arrives.** *(mirrors PRD UJ-3)* Jules, a photographer, sees an inbound aircraft in Main List, clicks to open Aircraft Detail, checks type + distance + the Direction Callout's predicted bearing. **Edge case:** if Prediction Confidence is Low (stale feed), the badge makes that visible so Jules knows the bearing might drift before framing. **Climax:** camera pre-aimed using the callout's bearing/elevation numbers. **Resolution:** Jules can glance at Compass View instead if a spatial rather than numeric read is preferred. `[ASSUMPTION: protagonist named "Jules" for consistency with UJ-1/UJ-2 — not specified by the user.]`
