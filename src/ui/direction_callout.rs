//! The Direction Assistance callout (FR-12) -- rendered both as a persistent
//! top-ranked callout on Main List and inside Aircraft Detail. One shared
//! component, not two divergent copies: the two mockups don't even agree
//! with each other on the callout's pixel styling (34px vs 28px number size,
//! neither matching DESIGN.md's declared `typography.data-lg`), so this
//! follows DESIGN.md's `components.direction-callout` token instead of
//! either mock -- the spines win on conflict with any mock (EXPERIENCE.md's
//! own stated rule, already invoked by Stories 1.4 and 1.5).
//!
//! No Confidence badge, no right-side status column -- that's FR-10/Story
//! 3.2's job, not this one's, even though both mockups show one alongside
//! the callout.

use eframe::egui;

use crate::domain;

use super::theme;

/// Renders the Direction Assistance callout. `label` is the small heading
/// above the callout ("Direction Assistance · Top Ranked" on Main List,
/// "Direction Assistance" alone on Aircraft Detail, whose own header already
/// shows aircraft identity). `identity_line`, when `Some`, renders a small
/// callsign/type/route subline below the numbers -- used on Main List so
/// "top-ranked" is unambiguous about which aircraft it refers to; `None` on
/// Aircraft Detail, which doesn't need it.
pub fn render(
    ui: &mut egui::Ui,
    dark_mode: bool,
    bearing_deg: f64,
    elevation_deg: Option<f64>,
    label: &str,
    identity_line: Option<&str>,
) {
    let palette = theme::Palette::for_theme(dark_mode);

    egui::Frame::new()
        .fill(palette.surface_overlay)
        .stroke(egui::Stroke::new(1.0_f32, palette.border_hairline))
        .corner_radius(theme::rounding::MD)
        .inner_margin(theme::spacing::GUTTER as i8)
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(label.to_uppercase())
                        .font(theme::font_id_ui())
                        .color(palette.ink_secondary),
                );
                ui.add_space(theme::spacing::S1);
                ui.label(
                    egui::RichText::new(format!(
                        "Look {}",
                        domain::compass_direction_name(bearing_deg)
                    ))
                    .font(theme::font_id_ui())
                    .color(palette.ink_primary),
                );
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{bearing_deg:.0}°"))
                            .font(theme::font_id_data_lg())
                            .color(palette.accent_amber),
                    );
                    ui.label(
                        egui::RichText::new("BRG")
                            .font(theme::font_id_ui())
                            .color(palette.ink_secondary),
                    );
                    ui.add_space(theme::spacing::S3);
                    ui.label(
                        egui::RichText::new(format_elevation(elevation_deg))
                            .font(theme::font_id_data_lg())
                            .color(palette.accent_amber),
                    );
                    ui.label(
                        egui::RichText::new("ELEV")
                            .font(theme::font_id_ui())
                            .color(palette.ink_secondary),
                    );
                });
                if let Some(identity) = identity_line {
                    ui.add_space(theme::spacing::S2);
                    ui.label(
                        egui::RichText::new(identity)
                            .font(theme::font_id_ui())
                            .color(palette.ink_secondary),
                    );
                }
            });
        });
}

fn format_elevation(elevation_deg: Option<f64>) -> String {
    match elevation_deg {
        Some(elevation) => format!("{elevation:.0}°"),
        None => "—".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_elevation_renders_degrees_or_dash() {
        assert_eq!(format_elevation(Some(29.0)), "29°");
        assert_eq!(format_elevation(Some(-4.2)), "-4°");
        assert_eq!(format_elevation(None), "—");
    }

    #[test]
    fn render_does_not_panic_with_elevation_and_identity() {
        egui::__run_test_ui(|ui| {
            render(
                ui,
                true,
                318.0,
                Some(29.0),
                "Direction Assistance · Top Ranked",
                Some("UAL742 · B738 · DEN → ORD"),
            );
        });
    }

    #[test]
    fn render_does_not_panic_without_elevation_or_identity() {
        egui::__run_test_ui(|ui| {
            render(ui, false, 38.0, None, "Direction Assistance", None);
        });
    }
}
