//! The driving adapter: egui/eframe views.
//!
//! `FlightScopeApp` is the root `eframe::App` implementation -- the entry
//! point the UI toolkit calls into, so it lives here in `ui` rather than in
//! `app` (which is reserved for the Aircraft State Manager, architecture
//! AD-2). Story 1.1 scope was empty shell + theme only; Story 1.4 wires the
//! real Main List. Story 4.1 replaces the Story-1.1-era hardcoded theme
//! toggle with the real Settings surface (FR22).

mod compass;
mod confidence_badge;
mod detail;
mod direction_callout;
mod fids;
mod main_list;
mod settings;
mod theme;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;

// Depends on `app/`'s public API, not `ports::Location` directly (AD-1:
// "ui/ depends only on app/'s public state/API -- never directly on
// adapters/ or ports/"). `AircraftWithPrediction` is `app/`-owned (Story
// 3.1) for the same reason `ObserverLocationState` already is -- it's the
// published-snapshot shape, not a domain/ports type.
use crate::app::{
    self, AircraftMetadata, AircraftStateManager, AircraftWithPrediction, DataSourceStatus,
    LivePollParams, Location, ObserverLocationState, RankedAircraft, Route,
};
use crate::config::Config;

/// How often the UI polls the shared aircraft/location state for changes.
/// eframe's default reactive repaint mode only repaints on OS/input events,
/// so without an explicit `request_repaint_after` call, background-thread
/// updates (a resolved location, a fresh aircraft fetch) would never become
/// visible until the user happens to move the mouse over the window --
/// especially likely on Wayland's stricter damage-tracking model, this
/// project's actual target. A cheap 1-second poll keeps the list feeling
/// live without spinning the CPU.
const STATE_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Which "look at nearby aircraft" surface is currently shown in the central
/// panel -- Main List and Compass View are sibling projections of the same
/// data (EXPERIENCE.md Information Architecture), switched via a persistent
/// view-switcher control, not a navigation stack.
#[derive(Debug, Clone, Copy, PartialEq)]
enum View {
    MainList,
    Compass,
    Fids,
}

/// A `RankedAircraft` paired with the observer position at the moment it was
/// last actually seen live -- code review patch (Story 3.5): freezing both
/// together, not just the aircraft, keeps derived fields that combine both
/// (ETA overhead, Elevation Angle) consistent with AC #3's "all fields --
/// frozen at the moment it was last actually seen" once rendered from
/// `last_known_selected`, instead of silently recombining a frozen aircraft
/// position with wherever the observer happens to be *now*.
struct LastKnownSelection {
    ranked: RankedAircraft,
    observer: Location,
}

pub struct FlightScopeApp {
    /// The full current settings surface (Story 4.1) -- replaces the
    /// previous separate `dark_mode`/`detection_radius_km` fields, since
    /// Settings now edits `refresh_interval_s`/`units`/`provider`/
    /// `prediction_mode`/location too and every one of them needs the same
    /// "read for rendering, write through `app/`'s commit path" treatment.
    /// This is `ui/`'s own read-side mirror of the value `app/` owns --
    /// every mutation still flows through `manager.apply_settings_change`/
    /// `persist_config` (AD-7), never assigned to directly except in
    /// response to a confirmed `settings::render` commit.
    config: Config,
    /// Handle for calling `app/`'s Settings-commit API
    /// (`apply_settings_change`/`persist_config`) -- `Arc`-wrapped since
    /// `main.rs` also moves a clone into the background polling thread
    /// (Story 4.1).
    manager: Arc<AircraftStateManager>,
    /// Where `persist_config` writes `config` back to (Story 4.1, AD-7).
    config_path: std::path::PathBuf,
    aircraft_snapshot: Arc<Mutex<Vec<AircraftWithPrediction>>>,
    observer_location: Arc<Mutex<ObserverLocationState>>,
    data_source_status: Arc<Mutex<DataSourceStatus>>,
    /// Resolved routes for the current top `app::FIDS_TOP_N` aircraft,
    /// keyed by `icao_hex` (Story 6.2) -- read the same "shared state,
    /// unconditionally at the top of the frame" way `aircraft_snapshot`/
    /// `data_source_status` already are, even though only the FIDS view
    /// actually consumes it.
    top_routes: Arc<Mutex<HashMap<String, Route>>>,
    /// Resolved aircraft metadata for the same resolution set `top_routes`
    /// covers (Story 7.2) -- read the same "shared state, unconditionally at
    /// the top of the frame" way `top_routes` already is.
    resolved_metadata: Arc<Mutex<HashMap<String, AircraftMetadata>>>,
    /// Whether the Settings panel is open. Ephemeral UI-local state (AD-2's
    /// "expanded panels" exemption, same as `selected_icao_hex`) -- toggled
    /// by the persistent header entry point (EXPERIENCE.md IA), not a
    /// `View` variant (Settings is a utility surface, not a peer of Main
    /// List/Compass View).
    settings_open: bool,
    /// The aircraft currently shown in the Detail panel, if any. Ephemeral
    /// UI-local state (architecture AD-2's own "expanded panels" exemption)
    /// -- not `app/`-owned. If the selected aircraft disappears entirely
    /// from the live snapshot *and* nothing is retained in
    /// `last_known_selected` either, the panel auto-closes (Story 1.5 AC
    /// #7); otherwise Story 3.5 keeps it open showing last-known data.
    selected_icao_hex: Option<String>,
    /// The last aircraft+observer pair actually seen live for
    /// `selected_icao_hex` -- refreshed every frame it's found in the live
    /// snapshot, and reused (with confidence forced to `Low`, see
    /// `main_list::with_confidence_forced_to_low`) to keep Aircraft Detail
    /// open once it drops out (Story 3.5, AC #3/#4). Only used as a fallback
    /// when its `ranked.aircraft.icao_hex` still matches `selected_icao_hex`
    /// (review patch -- prevents rendering a previous selection's frozen
    /// data under a newly-selected identity). Same ephemeral UI-local state
    /// exemption as `selected_icao_hex`.
    last_known_selected: Option<LastKnownSelection>,
    /// Which central-panel surface is active. Ephemeral UI-local state, same
    /// AD-2 exemption as `selected_icao_hex` above.
    current_view: View,
    /// Index into the FIDS view's current top-N-ranked list of the entry
    /// currently displayed (Story 7.4) -- ephemeral UI-local presentation
    /// state, same AD-2 exemption as `current_view`; deliberately not
    /// `app/`-owned, since `app/` has no notion of "which board entry is on
    /// screen right now."
    fids_rotation_index: usize,
    /// When `fids_rotation_index` last advanced (Story 7.4) -- paired with
    /// `fids_rotation_index` above, same ephemeral UI-local exemption.
    fids_last_rotation: std::time::Instant,
    /// Compass View's zoom factor (Story 8.3) -- ephemeral UI-local
    /// presentation state, same AD-2 exemption as `current_view`/
    /// `fids_rotation_index`; never persisted to `Config`/`app/`. Resets to
    /// `compass::MIN_ZOOM` on entry into the Compass tab, mirroring the
    /// existing `fids_rotation_index` reset-on-tab-entry precedent below.
    compass_zoom: f32,
}

impl Default for FlightScopeApp {
    fn default() -> Self {
        Self {
            config: Config::default(), // dark_mode: true matches the DESIGN.md default
            manager: Arc::new(AircraftStateManager::new()),
            config_path: std::path::PathBuf::new(),
            aircraft_snapshot: Arc::new(Mutex::new(Vec::new())),
            observer_location: Arc::new(Mutex::new(ObserverLocationState::Pending)),
            data_source_status: Arc::new(Mutex::new(DataSourceStatus::Offline)),
            top_routes: Arc::new(Mutex::new(HashMap::new())),
            resolved_metadata: Arc::new(Mutex::new(HashMap::new())),
            settings_open: false,
            selected_icao_hex: None,
            last_known_selected: None,
            current_view: View::MainList,
            fids_rotation_index: 0,
            fids_last_rotation: std::time::Instant::now(),
            compass_zoom: compass::MIN_ZOOM,
        }
    }
}

impl FlightScopeApp {
    #[allow(clippy::too_many_arguments)] // each parameter is independently justified above; a params-struct wrapper isn't warranted by this story's scope (same precedent as app::start_polling)
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        aircraft_snapshot: Arc<Mutex<Vec<AircraftWithPrediction>>>,
        observer_location: Arc<Mutex<ObserverLocationState>>,
        data_source_status: Arc<Mutex<DataSourceStatus>>,
        top_routes: Arc<Mutex<HashMap<String, Route>>>,
        resolved_metadata: Arc<Mutex<HashMap<String, AircraftMetadata>>>,
        manager: Arc<AircraftStateManager>,
        config: Config,
        config_path: std::path::PathBuf,
    ) -> Self {
        theme::apply(&cc.egui_ctx, config.dark_mode);
        Self {
            config,
            manager,
            config_path,
            aircraft_snapshot,
            observer_location,
            data_source_status,
            top_routes,
            resolved_metadata,
            settings_open: false,
            selected_icao_hex: None,
            last_known_selected: None,
            current_view: View::MainList,
            fids_rotation_index: 0,
            fids_last_rotation: std::time::Instant::now(),
            compass_zoom: compass::MIN_ZOOM,
        }
    }

    /// The single source of truth for changing selection (Story 7.2) --
    /// keeps `ui/`'s own `selected_icao_hex` and `app/`'s resolution-scope
    /// signal (`AircraftStateManager::set_selected_aircraft`) from ever
    /// drifting apart. All selection changes go through this, never a bare
    /// `self.selected_icao_hex = ...` assignment.
    fn set_selection(&mut self, hex: Option<String>) {
        self.selected_icao_hex = hex.clone();
        self.manager.set_selected_aircraft(hex);
    }
}

impl eframe::App for FlightScopeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // See `STATE_POLL_INTERVAL` -- without this, background-thread
        // updates would never trigger a repaint under eframe's default
        // reactive mode.
        ui.ctx().request_repaint_after(STATE_POLL_INTERVAL);

        let top_panel_palette = theme::Palette::for_theme(self.config.dark_mode);
        egui::Panel::top("top_panel").show_inside(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.heading("FlightScope");
                ui.add_space(theme::spacing::S4);
                if let Some(view) = view_switcher(ui, &top_panel_palette, self.current_view) {
                    // Review patch (Story 7.4): reset the rotation clock on
                    // entry into the FIDS tab, not just on the empty-ranked
                    // and Pending/Failed paths inside `fids::render` itself --
                    // `fids_last_rotation` only ever advances while FIDS is
                    // the active view, so without this a user who opens FIDS
                    // more than `FIDS_ROTATION_INTERVAL` after app start (or
                    // after time spent on another view) would see the board
                    // immediately skip past the first entry instead of
                    // landing on it.
                    if view == View::Fids && self.current_view != View::Fids {
                        self.fids_rotation_index = 0;
                        self.fids_last_rotation = std::time::Instant::now();
                    }
                    // Story 8.3 AC #4: zoom resets to the default
                    // fully-zoomed-out view on entry into Compass, mirroring
                    // the `fids_rotation_index` reset above -- detected on
                    // the transition into the tab, not every frame spent on
                    // it (which would make the zoom control itself unusable).
                    if view == View::Compass && self.current_view != View::Compass {
                        self.compass_zoom = compass::MIN_ZOOM;
                    }
                    self.current_view = view;
                }
                ui.add_space(theme::spacing::S4);
                // Persistent header entry point (EXPERIENCE.md IA: "Settings
                // | Persistent entry point (header icon)") -- retires Story
                // 1.1's hardcoded Light/Dark toggle button; theme is now a
                // real Settings row (Task 3/8).
                if ui
                    .button(egui::RichText::new("⚙ Settings").font(theme::font_id_ui()))
                    .clicked()
                {
                    self.settings_open = !self.settings_open;
                }
            });
        });

        // Recovers from a poisoned lock rather than panicking, same
        // reasoning as `AircraftStateManager::snapshot()` -- a poisoned
        // mutex must not crash the render loop.
        //
        // `aircraft_snapshot` and `data_source_status` are locked together,
        // in the same order `start_polling` writes them (snapshot first,
        // then status) -- reading them separately could observe a frame
        // where freshly-published aircraft data is paired with the
        // *previous* cycle's status, or vice versa, exactly the kind of
        // "banner disagrees with data" mismatch this story exists to
        // prevent.
        let (snapshot, data_source_status, top_routes, resolved_metadata) = {
            let snapshot_guard = self
                .aircraft_snapshot
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let status_guard = self
                .data_source_status
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let top_routes_guard = self
                .top_routes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let resolved_metadata_guard = self
                .resolved_metadata
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            (
                snapshot_guard.clone(),
                *status_guard,
                top_routes_guard.clone(),
                resolved_metadata_guard.clone(),
            )
        };
        // Story 3.5 AC #1/#2: Main List, Compass View, and Aircraft Detail
        // all dim their data from this single value -- never inferred
        // locally per-surface, same principle already applied to the
        // banner above.
        let dimmed = data_source_status != DataSourceStatus::Live;
        let observer_location = self
            .observer_location
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();

        let observer_resolved = match &observer_location {
            ObserverLocationState::Resolved(observer) => Some(observer),
            _ => None,
        };

        status_banner(ui, &top_panel_palette, data_source_status);

        // Settings panel (Story 4.1) -- added before the Detail panel and
        // central panel for the same "panels claim screen space in the
        // order they're added" reasoning `detail::render`'s own doc comment
        // already documents.
        if self.settings_open {
            let (resolved_lat, resolved_lon, resolved_alt_m) = observer_resolved
                .map(|observer| (observer.latitude, observer.longitude, observer.altitude_m))
                .unwrap_or((0.0, 0.0, None));
            let (close_clicked, updated_config) = settings::render(
                ui,
                self.config.dark_mode,
                &self.config,
                resolved_lat,
                resolved_lon,
                resolved_alt_m,
            );
            if close_clicked {
                self.settings_open = false;
            }
            if let Some(new_config) = updated_config {
                // Applies immediately (this frame's `top_panel_palette` was
                // already computed with the old value, so the header itself
                // catches up next frame -- a one-frame lag, not a
                // correctness issue).
                theme::apply(ui.ctx(), new_config.dark_mode);
                // `app/` remains sole writer (AD-2/AD-7): persist the full
                // config, then push the polling-relevant subset through the
                // live-reload path -- never mutate `self.config` before
                // routing through `manager`.
                self.manager.persist_config(&new_config, &self.config_path);
                // Review patch: only push the live-reload/observer-location
                // update when a real position already exists -- otherwise
                // this would silently pin `observer_location` to
                // `(0.0, 0.0)` (null island) the moment *any* setting is
                // changed before FR-4 resolution completes (e.g. toggling
                // dark mode while Geoclue is still resolving), corrupting
                // distance/bearing for the rest of the session. The setting
                // itself still persists via `persist_config` above either
                // way, so it isn't lost -- it just doesn't reach the
                // (not-yet-running) polling loop until a location exists.
                if observer_resolved.is_some() {
                    let effective_lat = new_config
                        .location
                        .as_ref()
                        .map(|loc| loc.latitude)
                        .unwrap_or(resolved_lat);
                    let effective_lon = new_config
                        .location
                        .as_ref()
                        .map(|loc| loc.longitude)
                        .unwrap_or(resolved_lon);
                    let effective_alt_m = new_config.observer_altitude_m.or(resolved_alt_m);
                    self.manager.apply_settings_change(LivePollParams {
                        latitude: effective_lat,
                        longitude: effective_lon,
                        observer_altitude_m: effective_alt_m,
                        radius_km: new_config.detection_radius_km,
                        refresh_interval_s: new_config.refresh_interval_s,
                        prediction_mode: new_config.prediction_mode,
                    });
                }
                self.config = new_config;
            }
        }

        // Detail panel must be added before the central panel -- panels
        // claim screen space in the order they're added, and the central
        // panel has to claim whatever's left last (see detail::render's
        // doc comment).
        if let Some(selected_hex) = self.selected_icao_hex.clone() {
            // A second `ranked_aircraft` call alongside the one
            // `main_list::render` already makes internally below -- a
            // deliberate, acknowledged redundancy (see Dev Notes), not an
            // oversight.
            let found = observer_resolved.and_then(|observer| {
                app::ranked_aircraft(
                    &snapshot,
                    observer.latitude,
                    observer.longitude,
                    self.config.detection_radius_km,
                )
                .into_iter()
                .find(|entry| entry.aircraft.icao_hex == selected_hex)
                .map(|ranked| (ranked, observer.clone()))
            });

            // Refresh the last-known snapshot (aircraft + the observer
            // position at that moment) every frame the aircraft is still
            // genuinely live -- Story 3.5's "sticky" retention only kicks in
            // once it's actually gone. Freezing the observer alongside the
            // aircraft (review patch) keeps ETA/Elevation Angle -- which
            // combine both -- consistent once rendered from
            // `last_known_selected`, instead of silently recombining a
            // frozen aircraft position with wherever the observer is *now*.
            if let Some((ranked, observer)) = &found {
                self.last_known_selected = Some(LastKnownSelection {
                    ranked: ranked.clone(),
                    observer: observer.clone(),
                });
            }
            let is_dropped = found.is_none();

            // Prefer the live lookup; fall back to the last-known data
            // (confidence forced to Low) instead of auto-closing (AC #3/#4)
            // -- upgrades Story 1.5's AC #7, which auto-closed unconditionally.
            // Only accept the fallback when it actually belongs to the
            // *currently* selected aircraft (review patch) -- otherwise, on
            // a selection change where the newly-selected hex isn't found
            // on the very first frame it's looked up (a real race against
            // the background poll thread's own cadence), this would
            // silently render the *previous* selection's frozen data under
            // the new identity.
            let to_render = found.or_else(|| {
                self.last_known_selected
                    .as_ref()
                    .filter(|last_known| last_known.ranked.aircraft.icao_hex == selected_hex)
                    .map(|last_known| {
                        (
                            main_list::with_confidence_forced_to_low(last_known.ranked.clone()),
                            last_known.observer.clone(),
                        )
                    })
            });

            match (to_render, observer_resolved) {
                (Some((ranked, eta_observer)), Some(_)) => {
                    let detail_dimmed = dimmed || is_dropped;
                    let close_clicked = detail::render(
                        ui,
                        self.config.dark_mode,
                        &ranked,
                        eta_observer.latitude,
                        eta_observer.longitude,
                        eta_observer.altitude_m,
                        detail_dimmed,
                        self.config.units,
                        top_routes.get(&selected_hex),
                        resolved_metadata.get(&selected_hex),
                    );
                    if close_clicked {
                        self.set_selection(None);
                        self.last_known_selected = None;
                    }
                }
                _ => {
                    // Nothing renderable either way (never actually seen
                    // live before vanishing, or the only retained
                    // last-known data belongs to a different, previously
                    // selected aircraft), or the observer's own location
                    // became unresolved -- that specific edge case is
                    // unchanged from Story 1.5's original auto-close (AC #3
                    // scope boundary).
                    self.set_selection(None);
                    self.last_known_selected = None;
                }
            }
        }

        egui::CentralPanel::default().show_inside(ui, |ui| {
            ui.add_space(theme::spacing::S4);

            let clicked_hex = match self.current_view {
                View::MainList => {
                    ui.label(egui::RichText::new("Flights Nearby").font(theme::font_id_heading()));
                    ui.add_space(theme::spacing::S2);

                    let mut clicked_hex = None;
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let ctx = ui.ctx().clone(); // cheap: Context is Arc-backed
                        clicked_hex = main_list::render(
                            ui,
                            &ctx,
                            self.config.dark_mode,
                            &snapshot,
                            &observer_location,
                            self.config.detection_radius_km,
                            self.selected_icao_hex.as_deref(),
                            dimmed,
                            self.config.units,
                            &top_routes,
                            &resolved_metadata,
                        );
                    });
                    clicked_hex
                }
                View::Compass => {
                    ui.label(egui::RichText::new("Compass View").font(theme::font_id_heading()));
                    ui.add_space(theme::spacing::S2);

                    // No `ScrollArea` -- the rose is a fixed square region
                    // sized to the available space, it doesn't need one.
                    compass::render(
                        ui,
                        self.config.dark_mode,
                        &snapshot,
                        &observer_location,
                        self.config.detection_radius_km,
                        self.selected_icao_hex.as_deref(),
                        dimmed,
                        self.config.units,
                        &mut self.compass_zoom,
                        &top_routes,
                        &resolved_metadata,
                    )
                }
                View::Fids => {
                    ui.label(egui::RichText::new("FIDS").font(theme::font_id_heading()));
                    ui.add_space(theme::spacing::S2);

                    // No `ScrollArea` -- exactly one rotating board entry
                    // (Story 7.4), same fixed-region reasoning `View::Compass`
                    // already uses. Doesn't feed `clicked_hex` (Story 6.2:
                    // FIDS rows have no click/selection handling).
                    let ctx = ui.ctx().clone(); // cheap: Context is Arc-backed
                    // Story 8.1: read fresh via its own separate lock, unlike
                    // `top_routes`/`resolved_metadata` above -- `resolved_logos`
                    // accumulates independently and isn't subject to the same
                    // same-cycle-consistency concern that pairing solves (see
                    // `app/mod.rs`'s own doc comment on `resolved_logos`), so
                    // it doesn't need to be read as part of that paired-lock
                    // block.
                    let resolved_logos = self.manager.resolved_logos();
                    // Same independent-lock reasoning as `resolved_logos`
                    // just above -- manufacturer logos accumulate on their
                    // own schedule too.
                    let resolved_manufacturer_logos = self.manager.resolved_manufacturer_logos();
                    fids::render(
                        ui,
                        &ctx,
                        self.config.dark_mode,
                        &snapshot,
                        &observer_location,
                        self.config.detection_radius_km,
                        &top_routes,
                        &resolved_metadata,
                        &resolved_logos,
                        &resolved_manufacturer_logos,
                        dimmed,
                        self.config.units,
                        &mut self.fids_rotation_index,
                        &mut self.fids_last_rotation,
                    );
                    None
                }
            };

            if let Some(hex) = clicked_hex {
                self.set_selection(Some(hex));
            }
        });
    }
}

/// Persistent List/Compass tabs (`components.view-switcher`). Returns the
/// newly clicked view, if any this frame -- same "return what changed, let
/// the caller commit it" pattern `main_list::render`'s click handling
/// already established, rather than mutating state directly here.
///
/// A plain `ui.button` doesn't expose per-state fill/text-color control
/// tightly enough to match the token's `background`/`active-background`/
/// `active-indicator-color` fields, so this hand-rolls two `egui::Frame` +
/// `RichText` pairs -- the same "no built-in widget fits, paint it
/// directly" approach `direction_callout.rs` already uses.
fn view_switcher(ui: &mut egui::Ui, palette: &theme::Palette, current_view: View) -> Option<View> {
    let mut clicked_view = None;

    egui::Frame::new()
        .fill(palette.surface_raised)
        .corner_radius(theme::rounding::SM)
        .inner_margin(theme::spacing::S1 as i8)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (view, label) in [
                    (View::MainList, "List"),
                    (View::Compass, "Compass"),
                    (View::Fids, "FIDS"),
                ] {
                    let active = view == current_view;
                    let (fill, text_color) = if active {
                        (palette.surface_overlay, palette.accent_amber)
                    } else {
                        (egui::Color32::TRANSPARENT, palette.ink_secondary)
                    };
                    let tab_response = egui::Frame::new()
                        .fill(fill)
                        .corner_radius(theme::rounding::SM)
                        .inner_margin(egui::Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(label)
                                    .font(theme::font_id_ui())
                                    .color(text_color),
                            );
                        })
                        .response;
                    let interact_response = ui.interact(
                        tab_response.rect,
                        egui::Id::new(("view_switcher_tab", label)),
                        egui::Sense::click(),
                    );
                    if interact_response.clicked() {
                        clicked_view = Some(view);
                    }
                }
            });
        });

    clicked_view
}

/// The persistent AD-2 status banner (AC #5): renders nothing for
/// `DataSourceStatus::Live` (the common case shouldn't cost vertical space),
/// a short `Stale`/`Offline` label otherwise. Single call site in `ui()`, the
/// same "single-use helper stays inline, not a new file" precedent
/// `view_switcher` above already established -- unlike `direction_callout.rs`
/// /`confidence_badge.rs`, which each have multiple call sites.
///
/// No DESIGN.md token names a banner (confirmed by inspection) -- `accent_red`
/// text/border on a `surface_overlay` background is a reasonable, disclosed
/// default, following the same "no token exists, reuse an established theme
/// color" *principle* Story 3.2's `confidence_badge.rs` already set --
/// though that component's own actual treatment differs (a solid `accent_*`
/// fill with `surface_base` text), since a badge and a full-width banner
/// call for different visual weight.
fn status_banner(ui: &mut egui::Ui, palette: &theme::Palette, status: DataSourceStatus) {
    let label = match status {
        DataSourceStatus::Live => return,
        DataSourceStatus::Stale => "Stale — showing cached data",
        DataSourceStatus::Offline => "Offline — no data source reachable",
    };

    egui::Frame::new()
        .fill(palette.surface_overlay)
        .stroke(egui::Stroke::new(1.0_f32, palette.accent_red))
        .corner_radius(theme::rounding::SM)
        .inner_margin(egui::Margin::symmetric(
            theme::spacing::S3 as i8,
            theme::spacing::S2 as i8,
        ))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(label)
                    .font(theme::font_id_ui())
                    .color(palette.accent_red),
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_dark_mode() {
        // AC #4: dark is the DESIGN.md default.
        assert!(FlightScopeApp::default().config.dark_mode);
    }

    #[test]
    fn a_non_default_config_dark_mode_is_reflected_on_construction() {
        // `FlightScopeApp::new`'s only logic beyond field assignment is
        // `theme::apply(&cc.egui_ctx, config.dark_mode)` (covered directly
        // by `theme.rs`'s own tests) -- `new` itself can't be unit-tested
        // here since `eframe::CreationContext` isn't constructible outside
        // a real `eframe::run_native` run. This exercises the same
        // struct-construction pattern with a non-default `Config` to
        // confirm `dark_mode: false` genuinely round-trips into `.config`,
        // rather than something silently defaulting it back to `true`.
        let app = FlightScopeApp {
            config: Config {
                dark_mode: false,
                ..Config::default()
            },
            ..FlightScopeApp::default()
        };
        assert!(!app.config.dark_mode);
    }

    #[test]
    fn set_selection_updates_both_ui_local_state_and_the_shared_manager_signal() {
        // Story 7.2: `set_selection` is the single source of truth for
        // selection changes -- unlike the full `ui()` render loop (which
        // needs a real `eframe::CreationContext`, not constructible in
        // tests), this method itself needs no render context at all, so it
        // can be exercised directly against a `Default`-constructed app.
        let mut app = FlightScopeApp::default();
        let manager = Arc::clone(&app.manager);

        app.set_selection(Some("abc123".to_string()));
        assert_eq!(app.selected_icao_hex, Some("abc123".to_string()));
        assert_eq!(
            *manager.selected_aircraft_handle().lock().unwrap(),
            Some("abc123".to_string())
        );

        app.set_selection(None);
        assert_eq!(app.selected_icao_hex, None);
        assert_eq!(*manager.selected_aircraft_handle().lock().unwrap(), None);
    }

    #[test]
    fn defaults_to_main_list_view() {
        assert_eq!(FlightScopeApp::default().current_view, View::MainList);
    }

    #[test]
    fn view_switcher_render_does_not_panic() {
        let palette = theme::Palette::for_theme(true);
        egui::__run_test_ui(|ui| {
            let _ = view_switcher(ui, &palette, View::MainList);
        });
    }

    /// Runs `view_switcher` across three synthetic frames on the same
    /// `Context` -- hover, press, release -- mirroring `main_list.rs`'s own
    /// `simulate_click` helper (Story 1.5), which already worked out that a
    /// widget's hover state isn't available until the frame after it first
    /// exists.
    fn simulate_tab_click(
        ctx: &egui::Context,
        pos: egui::Pos2,
        current_view: View,
    ) -> Option<View> {
        let palette = theme::Palette::for_theme(true);

        let hover = egui::RawInput {
            events: vec![egui::Event::PointerMoved(pos)],
            ..Default::default()
        };
        let _ = ctx.run_ui(hover, |ui| {
            view_switcher(ui, &palette, current_view);
        });

        let press = egui::RawInput {
            events: vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            }],
            ..Default::default()
        };
        let _ = ctx.run_ui(press, |ui| {
            view_switcher(ui, &palette, current_view);
        });

        let release = egui::RawInput {
            events: vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            }],
            ..Default::default()
        };
        let mut clicked_view = None;
        let _ = ctx.run_ui(release, |ui| {
            clicked_view = view_switcher(ui, &palette, current_view);
        });
        clicked_view
    }

    #[test]
    fn clicking_the_compass_tab_switches_the_view() {
        // Empirically measured (with the same `FontDefinitions::empty()`
        // test setup used here) rather than derived from font metrics that
        // aren't available without loaded fonts -- the "Compass" tab's
        // center in a fresh root `Ui`.
        let click_pos = egui::pos2(42.0, 13.0);

        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::empty());

        let clicked_view = simulate_tab_click(&ctx, click_pos, View::MainList);
        assert_eq!(clicked_view, Some(View::Compass));
    }

    #[test]
    fn clicking_the_already_active_list_tab_still_reports_it_clicked() {
        let click_pos = egui::pos2(14.0, 13.0);

        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::empty());

        let clicked_view = simulate_tab_click(&ctx, click_pos, View::MainList);
        assert_eq!(clicked_view, Some(View::MainList));
    }

    #[test]
    fn clicking_outside_both_tabs_returns_none() {
        let click_pos = egui::pos2(500.0, 500.0);

        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::empty());

        let clicked_view = simulate_tab_click(&ctx, click_pos, View::MainList);
        assert_eq!(clicked_view, None);
    }

    #[test]
    fn status_banner_does_not_panic_when_live() {
        let palette = theme::Palette::for_theme(true);
        egui::__run_test_ui(|ui| {
            status_banner(ui, &palette, DataSourceStatus::Live);
        });
    }

    #[test]
    fn status_banner_does_not_panic_when_stale() {
        let palette = theme::Palette::for_theme(true);
        egui::__run_test_ui(|ui| {
            status_banner(ui, &palette, DataSourceStatus::Stale);
        });
    }

    #[test]
    fn status_banner_does_not_panic_when_offline() {
        let palette = theme::Palette::for_theme(false);
        egui::__run_test_ui(|ui| {
            status_banner(ui, &palette, DataSourceStatus::Offline);
        });
    }
}
