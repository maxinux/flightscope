//! DESIGN.md token system: colors, typography, spacing, rounding.
//!
//! Values are transcribed verbatim from `DESIGN.md`'s frontmatter — do not
//! approximate or invent hex values here; if a token changes, change it there
//! first and mirror it here.
//!
//! Font embedding note: `typography.data`/`data-lg` (Departure Mono) and
//! `typography.ui`/`heading` (Inter) are NOT bundled in this story — DESIGN.md
//! itself flags Departure Mono's licensing as unverified. `FontId`s below use
//! egui's built-in monospace/proportional fonts as the fallback-chain default;
//! swapping in the real font files is a follow-up once licensing is confirmed.
//! egui's built-in fonts also do not carry a numeric weight axis, so
//! `heading`'s weight 600 is not currently distinguishable from `ui`'s 400 --
//! that requires a bundled bold variant, deferred for the same reason.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Shadow, Stroke};

pub mod colors {
    use eframe::egui::Color32;

    // Dark (default)
    pub const SURFACE_BASE: Color32 = Color32::from_rgb(0x0B, 0x0E, 0x12);
    pub const SURFACE_RAISED: Color32 = Color32::from_rgb(0x15, 0x1A, 0x21);
    pub const SURFACE_OVERLAY: Color32 = Color32::from_rgb(0x1D, 0x24, 0x2D);
    pub const INK_PRIMARY: Color32 = Color32::from_rgb(0xF5, 0xF1, 0xE8);
    pub const INK_SECONDARY: Color32 = Color32::from_rgb(0x8B, 0x93, 0xA1);
    pub const INK_DISABLED: Color32 = Color32::from_rgb(0x4A, 0x51, 0x5C);
    pub const ACCENT_AMBER: Color32 = Color32::from_rgb(0xFF, 0xB0, 0x00);
    pub const ACCENT_CYAN: Color32 = Color32::from_rgb(0x4F, 0xD8, 0xE8);
    pub const ACCENT_RED: Color32 = Color32::from_rgb(0xFF, 0x4D, 0x4D);
    pub const BORDER_HAIRLINE: Color32 = Color32::from_rgb(0x23, 0x2A, 0x33);

    // Light
    pub const SURFACE_BASE_LIGHT: Color32 = Color32::from_rgb(0xF7, 0xF5, 0xF0);
    /// Deliberate, spec-correct exception to the "no pure white" rule -- DESIGN.md
    /// names this token as `#FFFFFF` explicitly. Do not "fix" it.
    pub const SURFACE_RAISED_LIGHT: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
    pub const SURFACE_OVERLAY_LIGHT: Color32 = Color32::from_rgb(0xED, 0xEA, 0xE2);
    pub const INK_PRIMARY_LIGHT: Color32 = Color32::from_rgb(0x14, 0x18, 0x1D);
    pub const INK_SECONDARY_LIGHT: Color32 = Color32::from_rgb(0x5C, 0x64, 0x70);
    pub const INK_DISABLED_LIGHT: Color32 = Color32::from_rgb(0xA8, 0xAE, 0xB8);
    pub const ACCENT_AMBER_LIGHT: Color32 = Color32::from_rgb(0xB3, 0x6B, 0x00);
    pub const ACCENT_CYAN_LIGHT: Color32 = Color32::from_rgb(0x0E, 0x8F, 0xA3);
    pub const ACCENT_RED_LIGHT: Color32 = Color32::from_rgb(0xD6, 0x38, 0x38);
    pub const BORDER_HAIRLINE_LIGHT: Color32 = Color32::from_rgb(0xDE, 0xDA, 0xD0);
}

pub mod spacing {
    pub const S1: f32 = 4.0;
    pub const S2: f32 = 8.0;
    pub const S3: f32 = 12.0;
    pub const S4: f32 = 16.0;
    pub const S6: f32 = 24.0;
    pub const S8: f32 = 32.0;
    pub const GUTTER: f32 = 16.0;
    pub const LIST_ROW_GAP: f32 = 2.0;
}

pub mod rounding {
    pub const SM: u8 = 2;
    pub const MD: u8 = 4;
    pub const LG: u8 = 8;
    pub const DEFAULT: u8 = 4;
    pub const FULL: u8 = 255; // egui::CornerRadius is u8-based; "full/pill" rounding uses the max value, not the literal 9999px from DESIGN.md
}

pub fn font_id_data() -> FontId {
    FontId::new(14.0, FontFamily::Monospace)
}

pub fn font_id_data_lg() -> FontId {
    FontId::new(22.0, FontFamily::Monospace)
}

pub fn font_id_ui() -> FontId {
    FontId::new(13.0, FontFamily::Proportional)
}

pub fn font_id_heading() -> FontId {
    FontId::new(16.0, FontFamily::Proportional)
}

/// All theme-dependent colors for one mode, resolved once. Single point of
/// truth for "which color set is active" -- add new theme-aware colors here
/// rather than growing another standalone `if dark_mode {...} else {...}`
/// function.
pub struct Palette {
    pub surface_base: Color32,
    pub surface_raised: Color32,
    pub surface_overlay: Color32,
    pub ink_primary: Color32,
    pub ink_secondary: Color32,
    /// A real DESIGN.md token (`colors.ink-disabled`), resolved here for
    /// both themes and covered by `dark_colors_match_design_md`/
    /// `light_colors_match_design_md`/`palette_wires_ink_disabled_to_the_correct_dark_light_constant`
    /// -- deliberately unused in production so far, since no widget in this
    /// app currently has a disabled state (every Settings row is always
    /// interactive; no button/control is ever grayed out). Kept, not
    /// removed, so it's ready the moment a genuine disabled state exists,
    /// rather than needing DESIGN.md's own color re-derived from scratch
    /// then.
    #[allow(dead_code)]
    pub ink_disabled: Color32,
    pub border_hairline: Color32,
    pub accent_amber: Color32,
    pub accent_cyan: Color32,
    pub accent_red: Color32,
}

impl Palette {
    pub fn for_theme(dark_mode: bool) -> Self {
        if dark_mode {
            Self {
                surface_base: colors::SURFACE_BASE,
                surface_raised: colors::SURFACE_RAISED,
                surface_overlay: colors::SURFACE_OVERLAY,
                ink_primary: colors::INK_PRIMARY,
                ink_secondary: colors::INK_SECONDARY,
                ink_disabled: colors::INK_DISABLED,
                border_hairline: colors::BORDER_HAIRLINE,
                accent_amber: colors::ACCENT_AMBER,
                accent_cyan: colors::ACCENT_CYAN,
                accent_red: colors::ACCENT_RED,
            }
        } else {
            Self {
                surface_base: colors::SURFACE_BASE_LIGHT,
                surface_raised: colors::SURFACE_RAISED_LIGHT,
                surface_overlay: colors::SURFACE_OVERLAY_LIGHT,
                ink_primary: colors::INK_PRIMARY_LIGHT,
                ink_secondary: colors::INK_SECONDARY_LIGHT,
                ink_disabled: colors::INK_DISABLED_LIGHT,
                border_hairline: colors::BORDER_HAIRLINE_LIGHT,
                accent_amber: colors::ACCENT_AMBER_LIGHT,
                accent_cyan: colors::ACCENT_CYAN_LIGHT,
                accent_red: colors::ACCENT_RED_LIGHT,
            }
        }
    }
}

/// Applies the DESIGN.md token system to the egui context: colors, rounding,
/// and shadow elimination (DESIGN.md#Elevation & Depth: flat surfaces + glow
/// only, no drop shadows).
pub fn apply(ctx: &egui::Context, dark_mode: bool) {
    let mut visuals = if dark_mode {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    let palette = Palette::for_theme(dark_mode);

    visuals.panel_fill = palette.surface_base;
    visuals.window_fill = palette.surface_raised;
    visuals.extreme_bg_color = palette.surface_overlay;
    visuals.override_text_color = Some(palette.ink_primary);
    visuals.window_stroke = Stroke::new(1.0_f32, palette.border_hairline);

    // No drop shadows anywhere -- flat surfaces + glow only.
    visuals.window_shadow = Shadow::NONE;
    visuals.popup_shadow = Shadow::NONE;

    let corner_radius = CornerRadius::from(rounding::DEFAULT);
    visuals.window_corner_radius = corner_radius;
    visuals.menu_corner_radius = corner_radius;

    ctx.set_visuals(visuals);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_wires_accent_amber_to_the_correct_dark_light_constant() {
        assert_eq!(Palette::for_theme(true).accent_amber, colors::ACCENT_AMBER);
        assert_eq!(
            Palette::for_theme(false).accent_amber,
            colors::ACCENT_AMBER_LIGHT
        );
    }

    #[test]
    fn palette_wires_ink_disabled_to_the_correct_dark_light_constant() {
        assert_eq!(Palette::for_theme(true).ink_disabled, colors::INK_DISABLED);
        assert_eq!(
            Palette::for_theme(false).ink_disabled,
            colors::INK_DISABLED_LIGHT
        );
    }

    #[test]
    fn palette_wires_accent_cyan_to_the_correct_dark_light_constant() {
        assert_eq!(Palette::for_theme(true).accent_cyan, colors::ACCENT_CYAN);
        assert_eq!(
            Palette::for_theme(false).accent_cyan,
            colors::ACCENT_CYAN_LIGHT
        );
    }

    #[test]
    fn palette_wires_accent_red_to_the_correct_dark_light_constant() {
        assert_eq!(Palette::for_theme(true).accent_red, colors::ACCENT_RED);
        assert_eq!(
            Palette::for_theme(false).accent_red,
            colors::ACCENT_RED_LIGHT
        );
    }

    // Transcription checks against DESIGN.md frontmatter `colors:` -- catches
    // hex-value typos, which is the actual risk in this file (the values
    // themselves have no other source of truth to derive from).
    #[test]
    fn dark_colors_match_design_md() {
        assert_eq!(colors::SURFACE_BASE, Color32::from_rgb(0x0B, 0x0E, 0x12));
        assert_eq!(colors::SURFACE_RAISED, Color32::from_rgb(0x15, 0x1A, 0x21));
        assert_eq!(colors::SURFACE_OVERLAY, Color32::from_rgb(0x1D, 0x24, 0x2D));
        assert_eq!(colors::INK_PRIMARY, Color32::from_rgb(0xF5, 0xF1, 0xE8));
        assert_eq!(colors::INK_SECONDARY, Color32::from_rgb(0x8B, 0x93, 0xA1));
        assert_eq!(colors::INK_DISABLED, Color32::from_rgb(0x4A, 0x51, 0x5C));
        assert_eq!(colors::ACCENT_AMBER, Color32::from_rgb(0xFF, 0xB0, 0x00));
        assert_eq!(colors::ACCENT_CYAN, Color32::from_rgb(0x4F, 0xD8, 0xE8));
        assert_eq!(colors::ACCENT_RED, Color32::from_rgb(0xFF, 0x4D, 0x4D));
        assert_eq!(colors::BORDER_HAIRLINE, Color32::from_rgb(0x23, 0x2A, 0x33));
    }

    #[test]
    fn light_colors_match_design_md() {
        assert_eq!(
            colors::SURFACE_BASE_LIGHT,
            Color32::from_rgb(0xF7, 0xF5, 0xF0)
        );
        assert_eq!(
            colors::SURFACE_RAISED_LIGHT,
            Color32::from_rgb(0xFF, 0xFF, 0xFF)
        );
        assert_eq!(
            colors::SURFACE_OVERLAY_LIGHT,
            Color32::from_rgb(0xED, 0xEA, 0xE2)
        );
        assert_eq!(
            colors::INK_PRIMARY_LIGHT,
            Color32::from_rgb(0x14, 0x18, 0x1D)
        );
        assert_eq!(
            colors::INK_SECONDARY_LIGHT,
            Color32::from_rgb(0x5C, 0x64, 0x70)
        );
        assert_eq!(
            colors::INK_DISABLED_LIGHT,
            Color32::from_rgb(0xA8, 0xAE, 0xB8)
        );
        assert_eq!(
            colors::ACCENT_AMBER_LIGHT,
            Color32::from_rgb(0xB3, 0x6B, 0x00)
        );
        assert_eq!(
            colors::ACCENT_CYAN_LIGHT,
            Color32::from_rgb(0x0E, 0x8F, 0xA3)
        );
        assert_eq!(
            colors::ACCENT_RED_LIGHT,
            Color32::from_rgb(0xD6, 0x38, 0x38)
        );
        assert_eq!(
            colors::BORDER_HAIRLINE_LIGHT,
            Color32::from_rgb(0xDE, 0xDA, 0xD0)
        );
    }

    #[test]
    fn no_pure_black_and_only_the_documented_pure_white_exception() {
        let dark_set = [
            colors::SURFACE_BASE,
            colors::SURFACE_RAISED,
            colors::SURFACE_OVERLAY,
            colors::INK_PRIMARY,
            colors::INK_SECONDARY,
            colors::INK_DISABLED,
        ];
        let light_set_excluding_documented_exception = [
            colors::SURFACE_BASE_LIGHT,
            // SURFACE_RAISED_LIGHT is the documented #FFFFFF exception -- excluded here.
            colors::SURFACE_OVERLAY_LIGHT,
            colors::INK_PRIMARY_LIGHT,
            colors::INK_SECONDARY_LIGHT,
            colors::INK_DISABLED_LIGHT,
        ];
        let black = Color32::from_rgb(0, 0, 0);
        let white = Color32::from_rgb(255, 255, 255);
        for c in dark_set
            .into_iter()
            .chain(light_set_excluding_documented_exception)
        {
            assert_ne!(c, black, "no surface/ink token should be pure black");
            assert_ne!(
                c, white,
                "no surface/ink token besides the documented exception should be pure white"
            );
        }
        assert_eq!(
            colors::SURFACE_RAISED_LIGHT,
            white,
            "the one documented exception"
        );
    }

    #[test]
    fn spacing_and_rounding_match_design_md() {
        assert_eq!(spacing::S1, 4.0);
        assert_eq!(spacing::S2, 8.0);
        assert_eq!(spacing::S3, 12.0);
        assert_eq!(spacing::S4, 16.0);
        assert_eq!(spacing::S6, 24.0);
        assert_eq!(spacing::S8, 32.0);
        assert_eq!(spacing::GUTTER, 16.0);
        assert_eq!(spacing::LIST_ROW_GAP, 2.0);
        assert_eq!(rounding::SM, 2);
        assert_eq!(rounding::MD, 4);
        assert_eq!(rounding::LG, 8);
        assert_eq!(rounding::DEFAULT, 4);
        assert_eq!(rounding::FULL, 255);
    }

    #[test]
    fn typography_sizes_match_design_md() {
        assert_eq!(font_id_data().size, 14.0);
        assert_eq!(font_id_data_lg().size, 22.0);
        assert_eq!(font_id_ui().size, 13.0);
        assert_eq!(font_id_heading().size, 16.0);
        assert_eq!(font_id_data().family, FontFamily::Monospace);
        assert_eq!(font_id_data_lg().family, FontFamily::Monospace);
        assert_eq!(font_id_ui().family, FontFamily::Proportional);
        assert_eq!(font_id_heading().family, FontFamily::Proportional);
    }

    #[test]
    fn apply_eliminates_shadows_for_both_themes() {
        // Smoke test that apply() doesn't panic and produces a Visuals with
        // shadows zeroed, for both themes (DESIGN.md#Elevation & Depth).
        for dark_mode in [true, false] {
            let ctx = egui::Context::default();
            apply(&ctx, dark_mode);
            let visuals = ctx.global_style().visuals.clone();
            assert_eq!(visuals.window_shadow, Shadow::NONE);
            assert_eq!(visuals.popup_shadow, Shadow::NONE);
        }
    }
}
