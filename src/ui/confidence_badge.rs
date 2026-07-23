//! The Confidence badge (FR-10) -- a small color-coded pill showing how much
//! to trust a `Prediction`'s projected position, per FR-10's exact High/
//! Medium/Low thresholds (already computed by `domain::prediction_confidence`,
//! Story 3.1). Rendered as a sibling element directly after the Direction
//! Assistance callout on Main List and Aircraft Detail, and inline in each
//! Main List row -- never baked into `direction_callout::render` itself (see
//! that file's own module doc comment, which already flags this as FR-10/
//! Story 3.2's job).
//!
//! Not wired into Compass View -- explicit scope boundary, this story's own
//! AC #4 (neither epics.md's AC text nor the Compass View mockup shows a
//! badge there, unlike Main List/Aircraft Detail).

use eframe::egui;

use crate::domain::PredictionConfidence;

use super::theme;

/// Renders a small color-coded pill: a *solid* fill of the confidence color
/// (DESIGN.md's `components.confidence-badge` `high-color`/`medium-color`/
/// `low-color` tokens, literally), `theme::rounding::FULL` corners, and a
/// text label in `palette.surface_base` (the token's `foreground-color`) --
/// color always paired with text, never color alone (EXPERIENCE.md
/// Accessibility Floor). Solid fill, not the mockup's translucent
/// low-opacity tint CSS -- DESIGN.md's token spec wins on conflict with a
/// mock, the same precedent Story 2.1's AC #3 already applied.
pub fn render(ui: &mut egui::Ui, palette: &theme::Palette, confidence: PredictionConfidence) {
    let (color, label) = badge_style(confidence, palette);
    egui::Frame::new()
        .fill(color)
        .corner_radius(theme::rounding::FULL)
        .inner_margin(egui::Margin::symmetric(
            theme::spacing::S2 as i8,
            theme::spacing::S1 as i8,
        ))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(label)
                    .font(theme::font_id_ui())
                    .color(palette.surface_base),
            );
        });
}

/// Maps a `PredictionConfidence` to its badge color + label -- extracted as
/// a pure, independently unit-testable function rather than buried inside
/// paint code, the same precedent Story 2.2's own code review established
/// for `compass.rs`'s `marker_style`.
fn badge_style(
    confidence: PredictionConfidence,
    palette: &theme::Palette,
) -> (egui::Color32, &'static str) {
    match confidence {
        PredictionConfidence::High => (palette.accent_cyan, "HIGH"),
        PredictionConfidence::Medium => (palette.accent_amber, "MEDIUM"),
        PredictionConfidence::Low => (palette.accent_red, "LOW"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_style_high_is_cyan() {
        let palette = theme::Palette::for_theme(true);
        let (color, label) = badge_style(PredictionConfidence::High, &palette);
        assert_eq!(color, palette.accent_cyan);
        assert_eq!(label, "HIGH");
    }

    #[test]
    fn badge_style_medium_is_amber() {
        let palette = theme::Palette::for_theme(true);
        let (color, label) = badge_style(PredictionConfidence::Medium, &palette);
        assert_eq!(color, palette.accent_amber);
        assert_eq!(label, "MEDIUM");
    }

    #[test]
    fn badge_style_low_is_red() {
        let palette = theme::Palette::for_theme(true);
        let (color, label) = badge_style(PredictionConfidence::Low, &palette);
        assert_eq!(color, palette.accent_red);
        assert_eq!(label, "LOW");
    }

    #[test]
    fn render_does_not_panic_for_any_confidence() {
        for dark_mode in [true, false] {
            let palette = theme::Palette::for_theme(dark_mode);
            for confidence in [
                PredictionConfidence::High,
                PredictionConfidence::Medium,
                PredictionConfidence::Low,
            ] {
                egui::__run_test_ui(|ui| {
                    render(ui, &palette, confidence);
                });
            }
        }
    }
}
