//! The driving adapter: egui/eframe views.
//!
//! `FlightScopeApp` is the root `eframe::App` implementation -- the entry
//! point the UI toolkit calls into, so it lives here in `ui` rather than in
//! `app` (which is reserved for the Aircraft State Manager, architecture
//! AD-2). Story 1.1 scope was empty shell + theme only; Story 1.4 wires the
//! real Main List. The theme toggle is still a hardcoded stand-in for the
//! Settings control that lands in Epic 4 Story 4.1.

mod compass;
mod confidence_badge;
mod detail;
mod direction_callout;
mod main_list;
mod theme;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;

// Depends on `app/`'s public API, not `ports::Location` directly (AD-1:
// "ui/ depends only on app/'s public state/API -- never directly on
// adapters/ or ports/"). `AircraftWithPrediction` is `app/`-owned (Story
// 3.1) for the same reason `ObserverLocationState` already is -- it's the
// published-snapshot shape, not a domain/ports type.
use crate::app::{AircraftWithPrediction, ObserverLocationState};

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
}

pub struct FlightScopeApp {
    dark_mode: bool,
    aircraft_snapshot: Arc<Mutex<Vec<AircraftWithPrediction>>>,
    observer_location: Arc<Mutex<ObserverLocationState>>,
    detection_radius_km: f64,
    /// The aircraft currently shown in the Detail panel, if any. Ephemeral
    /// UI-local state (architecture AD-2's own "expanded panels" exemption)
    /// -- not `app/`-owned. If the selected aircraft disappears entirely
    /// from the live snapshot, the panel auto-closes (Story 1.5 AC #7);
    /// Story 3.5 later upgrades this to "stays open with last-known data."
    selected_icao_hex: Option<String>,
    /// Which central-panel surface is active. Ephemeral UI-local state, same
    /// AD-2 exemption as `selected_icao_hex` above.
    current_view: View,
}

impl Default for FlightScopeApp {
    fn default() -> Self {
        Self {
            dark_mode: true, // dark is the DESIGN.md default
            aircraft_snapshot: Arc::new(Mutex::new(Vec::new())),
            observer_location: Arc::new(Mutex::new(ObserverLocationState::Pending)),
            detection_radius_km: 50.0,
            selected_icao_hex: None,
            current_view: View::MainList,
        }
    }
}

impl FlightScopeApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        aircraft_snapshot: Arc<Mutex<Vec<AircraftWithPrediction>>>,
        observer_location: Arc<Mutex<ObserverLocationState>>,
        detection_radius_km: f64,
    ) -> Self {
        let dark_mode = true; // dark is the DESIGN.md default
        theme::apply(&cc.egui_ctx, dark_mode);
        Self {
            dark_mode,
            aircraft_snapshot,
            observer_location,
            detection_radius_km,
            selected_icao_hex: None,
            current_view: View::MainList,
        }
    }
}

impl eframe::App for FlightScopeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // See `STATE_POLL_INTERVAL` -- without this, background-thread
        // updates would never trigger a repaint under eframe's default
        // reactive mode.
        ui.ctx().request_repaint_after(STATE_POLL_INTERVAL);

        let top_panel_palette = theme::Palette::for_theme(self.dark_mode);
        egui::Panel::top("top_panel").show_inside(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.heading("FlightScope");
                ui.add_space(theme::spacing::S4);
                if let Some(view) = view_switcher(ui, &top_panel_palette, self.current_view) {
                    self.current_view = view;
                }
                ui.add_space(theme::spacing::S4);
                // Story 1.1 hardcoded stand-in for the Epic 4 Settings theme control --
                // exercises the theme::apply dark/light capability, not a polished UI.
                if ui
                    .button(if self.dark_mode {
                        "Light mode"
                    } else {
                        "Dark mode"
                    })
                    .clicked()
                {
                    self.dark_mode = !self.dark_mode;
                    theme::apply(ui.ctx(), self.dark_mode);
                }
            });
        });

        // Recovers from a poisoned lock rather than panicking, same
        // reasoning as `AircraftStateManager::snapshot()` -- a poisoned
        // mutex must not crash the render loop.
        let snapshot = self
            .aircraft_snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let observer_location = self
            .observer_location
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();

        let observer_resolved = match &observer_location {
            ObserverLocationState::Resolved(observer) => Some(observer),
            _ => None,
        };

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
                main_list::ranked_aircraft(
                    &snapshot,
                    observer.latitude,
                    observer.longitude,
                    self.detection_radius_km,
                )
                .into_iter()
                .find(|entry| entry.aircraft.icao_hex == selected_hex)
            });

            match (found, observer_resolved) {
                (Some(ranked), Some(observer)) => {
                    let close_clicked = detail::render(
                        ui,
                        self.dark_mode,
                        &ranked,
                        observer.latitude,
                        observer.longitude,
                        observer.altitude_m,
                    );
                    if close_clicked {
                        self.selected_icao_hex = None;
                    }
                }
                _ => {
                    // Selected aircraft dropped out of range/the feed, or
                    // location isn't resolved anymore -- auto-close (AC #7).
                    self.selected_icao_hex = None;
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
                            self.dark_mode,
                            &snapshot,
                            &observer_location,
                            self.detection_radius_km,
                            self.selected_icao_hex.as_deref(),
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
                        self.dark_mode,
                        &snapshot,
                        &observer_location,
                        self.detection_radius_km,
                        self.selected_icao_hex.as_deref(),
                    )
                }
            };

            if let Some(hex) = clicked_hex {
                self.selected_icao_hex = Some(hex);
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
                for (view, label) in [(View::MainList, "List"), (View::Compass, "Compass")] {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_dark_mode() {
        // AC #4: dark is the DESIGN.md default.
        assert!(FlightScopeApp::default().dark_mode);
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
}
