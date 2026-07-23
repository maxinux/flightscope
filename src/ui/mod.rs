//! The driving adapter: egui/eframe views.
//!
//! `FlightScopeApp` is the root `eframe::App` implementation -- the entry
//! point the UI toolkit calls into, so it lives here in `ui` rather than in
//! `app` (which is reserved for the Aircraft State Manager, architecture
//! AD-2). Story 1.1 scope was empty shell + theme only; Story 1.4 wires the
//! real Main List. The theme toggle is still a hardcoded stand-in for the
//! Settings control that lands in Epic 4 Story 4.1.

mod detail;
mod direction_callout;
mod main_list;
mod theme;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;

// Depends on `app/`'s public API, not `ports::Location` directly (AD-1:
// "ui/ depends only on app/'s public state/API -- never directly on
// adapters/ or ports/").
use crate::app::ObserverLocationState;
use crate::domain::NormalizedAircraft;

/// How often the UI polls the shared aircraft/location state for changes.
/// eframe's default reactive repaint mode only repaints on OS/input events,
/// so without an explicit `request_repaint_after` call, background-thread
/// updates (a resolved location, a fresh aircraft fetch) would never become
/// visible until the user happens to move the mouse over the window --
/// especially likely on Wayland's stricter damage-tracking model, this
/// project's actual target. A cheap 1-second poll keeps the list feeling
/// live without spinning the CPU.
const STATE_POLL_INTERVAL: Duration = Duration::from_secs(1);

pub struct FlightScopeApp {
    dark_mode: bool,
    aircraft_snapshot: Arc<Mutex<Vec<NormalizedAircraft>>>,
    observer_location: Arc<Mutex<ObserverLocationState>>,
    detection_radius_km: f64,
    /// The aircraft currently shown in the Detail panel, if any. Ephemeral
    /// UI-local state (architecture AD-2's own "expanded panels" exemption)
    /// -- not `app/`-owned. If the selected aircraft disappears entirely
    /// from the live snapshot, the panel auto-closes (Story 1.5 AC #7);
    /// Story 3.5 later upgrades this to "stays open with last-known data."
    selected_icao_hex: Option<String>,
}

impl Default for FlightScopeApp {
    fn default() -> Self {
        Self {
            dark_mode: true, // dark is the DESIGN.md default
            aircraft_snapshot: Arc::new(Mutex::new(Vec::new())),
            observer_location: Arc::new(Mutex::new(ObserverLocationState::Pending)),
            detection_radius_km: 50.0,
            selected_icao_hex: None,
        }
    }
}

impl FlightScopeApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        aircraft_snapshot: Arc<Mutex<Vec<NormalizedAircraft>>>,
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
        }
    }
}

impl eframe::App for FlightScopeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // See `STATE_POLL_INTERVAL` -- without this, background-thread
        // updates would never trigger a repaint under eframe's default
        // reactive mode.
        ui.ctx().request_repaint_after(STATE_POLL_INTERVAL);

        egui::Panel::top("top_panel").show_inside(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.heading("FlightScope");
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
            ui.label(egui::RichText::new("Flights Nearby").font(theme::font_id_heading()));
            ui.add_space(theme::spacing::S2);

            egui::ScrollArea::vertical().show(ui, |ui| {
                let ctx = ui.ctx().clone(); // cheap: Context is Arc-backed
                let clicked_hex = main_list::render(
                    ui,
                    &ctx,
                    self.dark_mode,
                    &snapshot,
                    &observer_location,
                    self.detection_radius_km,
                );
                if let Some(hex) = clicked_hex {
                    self.selected_icao_hex = Some(hex);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_dark_mode() {
        // AC #4: dark is the DESIGN.md default.
        assert!(FlightScopeApp::default().dark_mode);
    }
}
