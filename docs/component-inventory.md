# Component Inventory

_Generated 2026-07-27 by the `bmad-document-project` deep scan (full rescan — refreshes the 2026-07-24 initial scan to cover Epics 5-8). Covers `src/ui/` — FlightScope's egui/eframe rendering layer._

FlightScope uses egui's immediate-mode model: every "component" below is a `render`-style function called each frame, not a retained widget tree. Components follow a consistent "return what changed, let the caller commit it" pattern (e.g. `main_list::render` returns a clicked ICAO hex, `settings::render` returns `(close_clicked, Option<Config>)`) rather than mutating shared state directly.

## Design system

| Element | File | Notes |
|---|---|---|
| `Palette` (dark/light), `spacing::*`, `rounding::*`, `font_id_*()` | `ui/theme.rs` | Values transcribed verbatim from the project's DESIGN.md token spec — colors/spacing/rounding must be changed there first, then mirrored here, never invented ad hoc. `ui/fids.rs` originates one deliberate exception (a larger callsign size, disclosed in its own doc comment) for its single-aircraft hero display, since DESIGN.md has no "display" scale. |

## Layout / Navigation

| Component | File | Purpose |
|---|---|---|
| `FlightScopeApp` (root `eframe::App`) | `ui/mod.rs` | Top panel (heading, view switcher, Settings button), status banner, Settings panel, Detail panel, central panel (List/Compass/FIDS). Owns all ephemeral UI-local state (selected aircraft, current view, settings-open flag, compass zoom, FIDS rotation state). |
| `view_switcher` | `ui/mod.rs` | Persistent List/Compass/FIDS three-way tab control (hand-rolled `egui::Frame` set — no built-in widget matched the DESIGN.md token's per-state fill/color needs). |
| `status_banner` | `ui/mod.rs` | Renders nothing when `DataSourceStatus::Live`; a Stale/Offline label otherwise. Single call site, not broken into its own file (unlike components with multiple call sites). |

## Display

| Component | File | Purpose |
|---|---|---|
| Main List (`render`, `ranked_aircraft`, `RankedAircraft`) | `ui/main_list.rs` | Ranks/renders aircraft rows by `domain::visibility_score`; click-to-select; top-ranked row gets the direction callout; rows show the resolved route/airline/type identity line where available. Consistent full-width row frame (Story 8.2). |
| Compass View (`render`) | `ui/compass.rs` | Zoomable compass rose (scroll/button zoom controls) sized to available space + plotted markers (amber = top-ranked "the one," cyan = others); click/hover on markers; selective callsign labels for eligible commercial flights only, not every marker. |
| Aircraft Detail (`render`) | `ui/detail.rs` | Side panel with full `NormalizedAircraft` field detail, ETA, elevation, formatted distance/altitude, plus resolved registration/manufacturer/type/registered-owner/route where an `AircraftMetadata`/`Route` lookup has resolved. |
| FIDS board (`render`, `render_board_entry`) | `ui/fids.rs` | Departures-board-style panel that rotates every ~6s through the top 5 nearby aircraft by Visibility Score, one at a time, filling the whole FIDS tab. Shows callsign, type/manufacturer, registration, distance/bearing, altitude/speed, and the resolved route — plus the resolved airline logo, or (new) a manufacturer logo fallback for aircraft with no resolved airline (private/GA traffic), right-justified in a reserved column at a fixed on-screen size. |
| Direction callout (`render`) | `ui/direction_callout.rs` | Shared "Look {compass direction}, {bearing}°, Elevation {angle}°" component — used by both Main List (top-ranked row) and Aircraft Detail. |
| Confidence badge (`render`) | `ui/confidence_badge.rs` | High/Medium/Low `PredictionConfidence` badge, shown wherever a `Prediction` is displayed. |

## Forms / Settings

| Component | File | Purpose |
|---|---|---|
| Settings panel (`render`) | `ui/settings.rs` | Live-editable surface over `config::Config`: location (lat/lon/altitude), detection radius (unit-aware km/mi presets + custom), refresh interval (provider-aware min/default bounds — OpenSky requires a longer minimum interval than ADS-B Exchange), prediction mode, dark mode, units, live-data provider. Inline per-field validation with visible error text (no silent clamping) via egui's cross-frame `Id`-keyed temp storage. |
| `numeric_row` | `ui/settings.rs` | Shared `DragValue` + validate + error-text row, parameterized by a `validate: fn(f64) -> Result<(), &'static str>`. Constructs its `DragValue` with `.update_while_editing(false)` — a fix for a bug where a typed edit's final value could be silently discarded before the commit check ever saw it (egui 0.34.3's `DragValue` only writes into the bound value on a keystroke frame by default, not on the frame focus is lost). |
| `enum_row<T>` | `ui/settings.rs` | Shared radio-style row for `Copy + PartialEq` enum settings (units, prediction mode, provider, etc.). |

## Shared formatting helpers

Each of `main_list.rs`, `compass.rs`, `detail.rs`, and `fids.rs` defines/reuses `format_distance`/`format_altitude` (unit-aware, using `Config::units` to choose km/mi and ft/m) — `main_list.rs` owns the canonical `pub(super)` implementations, reused by `fids.rs`; `detail.rs`/`compass.rs` keep their own local copies (deliberately not fully consolidated into one shared function across every file, a repeated but disclosed pattern in this codebase rather than an oversight). `detail.rs` similarly owns the canonical resolved-field fallback logic (`resolved_registration`/`resolved_manufacturer`/`resolved_aircraft_type`/`resolved_route_text`), reused by both `main_list.rs` and `fids.rs`.

## State management

There is no client-side state-management framework (Redux/Context-equivalent) — this is an immediate-mode GUI:

- **Shared/cross-thread state** lives in `app::AircraftStateManager` (see [architecture.md](./architecture.md#data-architecture)) and is read into local frame-scoped variables at the top of `FlightScopeApp::ui()`, including the resolved routes/metadata/airline-logos/manufacturer-logos maps.
- **Ephemeral UI-local state** (`settings_open`, `selected_icao_hex`, `last_known_selected`, `current_view`, `compass_zoom`, `fids_rotation_index`, `fids_last_rotation`) lives directly as fields on `FlightScopeApp` — explicitly exempted from AD-2's "single mutable-state owner" rule since it never needs to be visible outside `ui/`.
- **Per-widget transient state** (e.g. a Settings field's in-progress validation error, `DragValue`'s own drag-delta tracking) uses egui's built-in cross-frame `Id`-keyed temp storage (`ctx.data_mut`/`data`), not custom state containers.
