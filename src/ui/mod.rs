//! The driving adapter: egui/eframe views.
//!
//! `FlightScopeApp` is the root `eframe::App` implementation -- the entry
//! point the UI toolkit calls into, so it lives here in `ui` rather than in
//! `app` (which is reserved for the Aircraft State Manager, architecture
//! AD-2). Story 1.1 scope: empty shell + theme only. Real Main List content
//! is Story 1.4; the theme toggle here is a hardcoded stand-in for the
//! Settings control that lands in Epic 4 Story 4.1.

mod theme;

use eframe::egui;

pub struct FlightScopeApp {
    dark_mode: bool,
}

impl Default for FlightScopeApp {
    fn default() -> Self {
        Self { dark_mode: true } // dark is the DESIGN.md default
    }
}

impl FlightScopeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let app = Self::default();
        theme::apply(&cc.egui_ctx, app.dark_mode);
        app
    }
}

impl eframe::App for FlightScopeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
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

        egui::CentralPanel::default().show_inside(ui, |ui| {
            ui.add_space(theme::spacing::S4);
            ui.label(egui::RichText::new("Flights Nearby").font(theme::font_id_heading()));
            ui.add_space(theme::spacing::S2);
            ui.label(
                egui::RichText::new("No aircraft within radius.")
                    .font(theme::font_id_ui())
                    .color(theme::Palette::for_theme(self.dark_mode).ink_secondary),
            );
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
