# Component Inventory

_Generated 2026-07-24 by the `bmad-document-project` deep scan. Covers `src/ui/` — FlightScope's egui/eframe rendering layer._

FlightScope uses egui's immediate-mode model: every "component" below is a `render`-style function called each frame, not a retained widget tree. Components follow a consistent "return what changed, let the caller commit it" pattern (e.g. `main_list::render` returns a clicked ICAO hex, `settings::render` returns `(close_clicked, Option<Config>)`) rather than mutating shared state directly.

## Design system

| Element | File | Notes |
|---|---|---|
| `Palette` (dark/light), `spacing::*`, `rounding::*`, `font_id_*()` | `ui/theme.rs` | Values transcribed verbatim from the project's DESIGN.md token spec — colors/spacing/rounding must be changed there first, then mirrored here, never invented ad hoc. |

## Layout / Navigation

| Component | File | Purpose |
|---|---|---|
| `FlightScopeApp` (root `eframe::App`) | `ui/mod.rs` | Top panel (heading, view switcher, Settings button), status banner, Settings panel, Detail panel, central panel (List/Compass). Owns all ephemeral UI-local state (selected aircraft, current view, settings-open flag). |
| `view_switcher` | `ui/mod.rs` | Persistent List/Compass tab control (hand-rolled `egui::Frame` pair — no built-in widget matched the DESIGN.md token's per-state fill/color needs). |
| `status_banner` | `ui/mod.rs` | Renders nothing when `DataSourceStatus::Live`; a Stale/Offline label otherwise. Single call site, not broken into its own file (unlike components with multiple call sites). |

## Display

| Component | File | Purpose |
|---|---|---|
| Main List (`render`, `ranked_aircraft`, `RankedAircraft`) | `ui/main_list.rs` | Ranks/renders aircraft rows by `domain::visibility_score`; click-to-select; top-ranked row gets the direction callout. |
| Compass View (`render`) | `ui/compass.rs` | Static compass rose sized to available space + plotted markers (amber = top-ranked "the one," cyan = others); click/hover on markers. |
| Aircraft Detail (`render`) | `ui/detail.rs` | Side panel with full `NormalizedAircraft` field detail, ETA, elevation, formatted distance/altitude. |
| Direction callout (`render`) | `ui/direction_callout.rs` | Shared "Look {compass direction}, {bearing}°, Elevation {angle}°" component — used by both Main List (top-ranked row) and Aircraft Detail. |
| Confidence badge (`render`) | `ui/confidence_badge.rs` | High/Medium/Low `PredictionConfidence` badge, shown wherever a `Prediction` is displayed. |

## Forms / Settings

| Component | File | Purpose |
|---|---|---|
| Settings panel (`render`) | `ui/settings.rs` | Live-editable surface over `config::Config`: location (lat/lon/altitude), detection radius (presets + custom), refresh interval, prediction mode, dark mode, units, provider. Inline per-field validation with visible error text (no silent clamping) via egui's cross-frame `Id`-keyed temp storage. |
| `numeric_row` | `ui/settings.rs` | Shared `DragValue` + validate + error-text row, parameterized by a `validate: fn(f64) -> Result<(), &'static str>`. |
| `enum_row<T>` | `ui/settings.rs` | Shared radio-style row for `Copy + PartialEq` enum settings (units, prediction mode, provider, etc.). |

## Shared formatting helpers

Each of `main_list.rs`, `compass.rs`, and `detail.rs` defines its own private `format_distance`/`format_altitude` (unit-aware, using `Config::units` to choose km/mi and ft/m) — deliberately not consolidated into one shared function across files (kept local to each component, a repeated but disclosed pattern in this codebase rather than an oversight).

## State management

There is no client-side state-management framework (Redux/Context-equivalent) — this is an immediate-mode GUI:

- **Shared/cross-thread state** lives in `app::AircraftStateManager` (see [architecture.md](./architecture.md#data-architecture)) and is read into local frame-scoped variables at the top of `FlightScopeApp::ui()`.
- **Ephemeral UI-local state** (`settings_open`, `selected_icao_hex`, `last_known_selected`, `current_view`) lives directly as fields on `FlightScopeApp` — explicitly exempted from AD-2's "single mutable-state owner" rule since it never needs to be visible outside `ui/`.
- **Per-widget transient state** (e.g. a Settings field's in-progress validation error, `DragValue`'s own drag-delta tracking) uses egui's built-in cross-frame `Id`-keyed temp storage (`ctx.data_mut`/`data`), not custom state containers.
