---
name: FlightScope
description: Local-first aircraft spotting companion styled after an LED departures board — dark by default, technical, glanceable, no gamification.
status: final
sources:
  - "{project-root}/_bmad-output/planning-artifacts/prds/prd-FlightScope-2026-07-21/prd.md"
created: 2026-07-21
updated: 2026-07-21
colors:
  surface-base: '#0B0E12'
  surface-raised: '#151A21'
  surface-overlay: '#1D242D'
  ink-primary: '#F5F1E8'
  ink-secondary: '#8B93A1'
  ink-disabled: '#4A515C'
  accent-amber: '#FFB000'
  accent-cyan: '#4FD8E8'
  accent-red: '#FF4D4D'
  border-hairline: '#232A33'
  surface-base-light: '#F7F5F0'
  surface-raised-light: '#FFFFFF'
  surface-overlay-light: '#EDEAE2'
  ink-primary-light: '#14181D'
  ink-secondary-light: '#5C6470'
  ink-disabled-light: '#A8AEB8'
  accent-amber-light: '#B36B00'
  accent-cyan-light: '#0E8FA3'
  accent-red-light: '#D63838'
  border-hairline-light: '#DEDAD0'
typography:
  data:
    fontFamily: "'Departure Mono', ui-monospace, 'JetBrains Mono', monospace"
    fontWeight: 400
    fontSize: '14px'
    letterSpacing: '0.02em'
  data-lg:
    fontFamily: "'Departure Mono', ui-monospace, 'JetBrains Mono', monospace"
    fontWeight: 400
    fontSize: '22px'
    letterSpacing: '0.02em'
  ui:
    fontFamily: "Inter, system-ui, sans-serif"
    fontWeight: 400
    fontSize: '13px'
  heading:
    fontFamily: "Inter, system-ui, sans-serif"
    fontWeight: 600
    fontSize: '16px'
rounded:
  sm: '2px'
  md: '4px'
  lg: '8px'
  DEFAULT: '4px'
  full: '9999px'
spacing:
  '1': '4px'
  '2': '8px'
  '3': '12px'
  '4': '16px'
  '6': '24px'
  '8': '32px'
  gutter: '16px'
  list-row-gap: '2px'
components:
  list-row:
    background: '{colors.surface-raised}'
    background-selected: '{colors.surface-overlay}'
    border: '1px solid {colors.border-hairline}'
    radius: '{rounded.sm}'
    padding: '{spacing.3} {spacing.4}'
    callsign-color: '{colors.ink-primary}'
    callsign-font: '{typography.data}'
    meta-color: '{colors.ink-secondary}'
  confidence-badge:
    high-color: '{colors.accent-cyan}'
    medium-color: '{colors.accent-amber}'
    low-color: '{colors.accent-red}'
    foreground-color: '{colors.surface-base}'
    radius: '{rounded.full}'
  direction-callout:
    background: '{colors.surface-overlay}'
    accent-color: '{colors.accent-amber}'
    number-font: '{typography.data-lg}'
    radius: '{rounded.md}'
  compass-rose:
    ring-color: '{colors.border-hairline}'
    aircraft-marker-color: '{colors.accent-amber}'
    aircraft-marker-selected-color: '{colors.accent-cyan}'
    label-font: '{typography.data}'
  view-switcher:
    background: '{colors.surface-raised}'
    active-background: '{colors.surface-overlay}'
    active-indicator-color: '{colors.accent-amber}'
    label-font: '{typography.ui}'
    radius: '{rounded.sm}'
  settings-control:
    background: '{colors.surface-raised}'
    border: '1px solid {colors.border-hairline}'
    border-focus: '1px solid {colors.accent-amber}'
    label-color: '{colors.ink-secondary}'
    value-color: '{colors.ink-primary}'
    value-font: '{typography.ui}'
    radius: '{rounded.sm}'
---

## Brand & Style

FlightScope reads like an airport departures board that fits on your desktop — not a dashboard, not an app trying to look "modern SaaS." The reference point is `[ASSUMPTION: The Flight Wall — an open-source LED-matrix wall display showing live flight info as planes pass overhead — confirmed by user as primary inspiration; direct visual emulation, not just tonal influence.]` Technical, glanceable, a little retro-utilitarian, zero gamification or cute mascot energy. It should feel like *information appearing*, not like a product onboarding you.

## Colors

- **`surface-base` / `surface-base-light`** — the "board" itself. Near-black by default (`#0B0E12`), evoking an unlit LED matrix; the light variant (`#F7F5F0`) reads as a printed departures board rather than a washed-out dark-mode inversion.
- **`surface-raised` / `surface-overlay`** — list rows and the selected/detail state sit one and two steps up from base, giving depth without shadows (this is a flat, glow-based aesthetic — see Elevation & Depth).
- **`ink-primary`** — warm off-white (`#F5F1E8`), the "lit LED" text color for primary data (callsign, route). Never pure `#FFFFFF` — pure white reads as UI chrome, not glowing text.
- **`accent-amber`** — the signature color, standing in for the classic amber LED glow. Used for the top-ranked aircraft, Direction Assistance numbers, and anything the eye should land on first. `[ASSUMPTION: exact hue not specified by user — proposed as the closest common analog to LED-amber; confirm or swap.]`
- **`accent-cyan`** — secondary accent for anything actively "live/tracking" (selected compass marker, high-confidence badge) — cool contrast to amber's warmth, keeps the palette from reading as monochrome-orange.
- **`accent-red`** — reserved for alerts and low-confidence states only. Never decorative.
- **`border-hairline`** — the only structural line in the UI; rows separate by tone shift first, hairline second.

## Typography

- **`typography.data`** (14px) — every number, callsign, registration, and coordinate in list/detail contexts renders in a monospace face with a dot-matrix/LED sensibility. `[ASSUMPTION: "Departure Mono" proposed by name — a real open-source font designed for departure-board contexts — but its availability/licensing wasn't verified this session; a generic monospace fallback chain is included so nothing breaks if it's unavailable.]`
- **`typography.data-lg`** (22px) — same face, one step up, reserved for the Direction Callout's bearing/elevation numbers — the single most action-driving readout in the UI earns the largest data-face instance.
- **`typography.ui`** (13px) — labels, settings, body copy use a plain humanist sans (Inter) so the data face stays special-purpose, not the whole UI shouting in monospace.
- **`typography.heading`** (16px) — same family as UI, bolder weight, for section titles ("Flights Nearby," "Settings").

## Layout & Spacing

Tight, list-dense — this is a glanceable tool, not a spacious marketing surface. `spacing.list-row-gap` (2px) keeps rows nearly touching, board-like, rather than airy card spacing. `spacing.gutter` (16px) is the one consistent breathing-room value around panel edges.

## Elevation & Depth

No drop shadows — shadows imply a light source, which fights the "glowing display" concept. Depth comes from surface-tone steps (`surface-base` → `surface-raised` → `surface-overlay`) and, for the top-ranked/selected aircraft, a subtle accent-colored glow (implementation detail: outer box-glow using `accent-amber` at low opacity) rather than a shadow.

## Shapes

Low rounding throughout (`rounded.sm`/`md`, 2-4px) — sharp enough to read as technical/instrument-panel, not zero (avoids looking like raw LED-pixel blocks, which would fight readability at UI scale). `rounded.full` reserved for badges/pills only.

## Components

- **List row** (`components.list-row`) — the primary surface; callsign in `typography.data`/`ink-primary`, secondary line (route, altitude, distance) in `typography.ui`/`ink-secondary`.
- **Confidence badge** (`components.confidence-badge`) — small pill, color-coded per Prediction Confidence (High/Medium/Low), text set in `foreground-color` (the base-surface tone — dark text on the bright dark-mode fills, light text on the deepened light-mode fills) so the label is always readable, never color alone (see EXPERIENCE.md Accessibility Floor).
- **Direction callout** (`components.direction-callout`) — the "Look Northwest, 38°, Elevation 29°" readout, set in `typography.data-lg`, since it's the single most action-driving piece of information FlightScope shows.
- **Compass rose** (`components.compass-rose`) — hairline ring, aircraft as amber dots, selected aircraft in cyan. Behavioral spec (select/hover/open-detail) lives in EXPERIENCE.md Component Patterns.
- **View switcher** (`components.view-switcher`) — the persistent Main List / Compass / (later) AR / Map control; active tab gets `active-background` + an `active-indicator-color` underline/highlight in amber.
- **Settings control** (`components.settings-control`) — shared visual spec for every form control on the Settings surface (inputs, selects, toggles): label in `ink-secondary`, value in `ink-primary`/`typography.ui`, amber border on focus.

## Do's and Don'ts

- **Do** let `accent-amber` mean "primary/top-ranked" consistently everywhere it appears.
- **Do** pair every color-coded state (confidence, alerts) with a text label or icon, never color alone.
- **Don't** introduce drop shadows or skeuomorphic gradients — flat surfaces + glow only.
- **Don't** let `typography.data` bleed into body copy/settings — it's reserved for live flight data, or it loses its meaning.
- **Don't** use pure white or pure black — both surface and ink colors sit slightly warm/off-pure to avoid a sterile, generic-dark-mode look.
