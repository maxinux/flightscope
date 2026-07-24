//! The Aircraft Detail side panel (FR3) -- full identification info for a
//! selected aircraft.
//!
//! No `{components.detail-panel}` DESIGN.md token exists for this surface;
//! its visual composition (`surface-overlay` background, gutter padding, no
//! shadow) is originated here from DESIGN.md's own prose about surface-tone
//! depth steps ("list rows and the selected/detail state sit one and two
//! steps up from base") -- the same "no spec exists, this story originates
//! it" situation Story 1.4 hit for the Visibility Score formula.

use eframe::egui;

use crate::config::Units;
use crate::domain;

use super::confidence_badge;
use super::direction_callout;
use super::main_list::RankedAircraft;
use super::theme;

/// Renders the Aircraft Detail panel for `ranked` as a resizable side panel
/// -- not a floating overlay/`Window` -- so the Main List's own `ScrollArea`
/// stays completely undisturbed (AC #2's scroll-position requirement):
/// panels are independent layout siblings in egui, not layered content
/// requiring explicit state preservation across teardown/rebuild. Call this
/// **before** the central panel, since panels claim screen space in the
/// order they're added and the central panel must claim the remainder last.
///
/// Returns `true` if the close button was clicked this frame.
#[allow(clippy::too_many_arguments)] // each parameter is independently justified above; a params-struct wrapper isn't warranted by this story's scope (same precedent as app::start_polling / main_list::render)
pub fn render(
    ui: &mut egui::Ui,
    dark_mode: bool,
    ranked: &RankedAircraft,
    observer_latitude: f64,
    observer_longitude: f64,
    observer_altitude_m: Option<f64>,
    dimmed: bool,
    units: Units,
) -> bool {
    let palette = theme::Palette::for_theme(dark_mode);
    let mut close_clicked = false;
    let data_color = dimmed_ink_color(dimmed, &palette);

    egui::Panel::right("aircraft_detail_panel")
        .frame(
            egui::Frame::new()
                .fill(palette.surface_overlay)
                .inner_margin(theme::spacing::GUTTER as i8)
                .corner_radius(theme::rounding::MD),
        )
        // Bounded so the panel can't be dragged down to an illegible width
        // or up until it squeezes the Main List away entirely -- the
        // window's own default/min sizes (900x600 / 400x300, `main.rs`) put
        // this range comfortably within both.
        .size_range(260.0..=420.0)
        .default_size(320.0)
        .show_inside(ui, |ui| {
            if ui
                .button(egui::RichText::new("✕ Close").font(theme::font_id_ui()))
                .clicked()
            {
                close_clicked = true;
            }
            ui.add_space(theme::spacing::S3);

            let aircraft = &ranked.aircraft;

            ui.label(
                egui::RichText::new(aircraft.callsign.as_deref().unwrap_or("—"))
                    .font(theme::font_id_data_lg())
                    .color(data_color),
            );
            ui.add_space(theme::spacing::S2);

            let elevation = domain::elevation_deg(
                observer_altitude_m,
                aircraft.altitude_ft,
                ranked.distance_km,
            );
            direction_callout::render(
                ui,
                &palette,
                ranked.bearing_deg,
                elevation,
                "Direction Assistance",
                None,
            );
            if let Some(prediction) = &ranked.prediction {
                ui.add_space(theme::spacing::S1);
                confidence_badge::render(ui, &palette, prediction.confidence);
            }
            ui.add_space(theme::spacing::S3);

            // Owner/manufacturer/operator/origin/destination always render
            // "—" for now (AC #3): none of ADS-B Exchange's live feed
            // carries them, and "owner" specifically has no data source
            // named anywhere in any planning document at all.
            field_row(
                ui,
                &palette,
                "Registration",
                aircraft.registration.as_deref().unwrap_or("—"),
                data_color,
            );
            field_row(ui, &palette, "Owner", "—", data_color);
            field_row(
                ui,
                &palette,
                "Manufacturer",
                aircraft.manufacturer.as_deref().unwrap_or("—"),
                data_color,
            );
            field_row(
                ui,
                &palette,
                "Type",
                aircraft.aircraft_type.as_deref().unwrap_or("—"),
                data_color,
            );
            field_row(
                ui,
                &palette,
                "Operator",
                aircraft.operator.as_deref().unwrap_or("—"),
                data_color,
            );

            let route =
                domain::format_route(aircraft.origin.as_deref(), aircraft.destination.as_deref());
            field_row(ui, &palette, "Route", &route, data_color);

            field_row(
                ui,
                &palette,
                "Distance",
                &format_distance(ranked.distance_km, units),
                data_color,
            );
            field_row(
                ui,
                &palette,
                "Bearing",
                &format!(
                    "{} {:.0}°",
                    domain::compass_abbreviation(ranked.bearing_deg),
                    ranked.bearing_deg
                ),
                data_color,
            );
            field_row(
                ui,
                &palette,
                "Elevation Angle",
                &format_elevation(elevation),
                data_color,
            );
            field_row(
                ui,
                &palette,
                "Altitude",
                &aircraft
                    .altitude_ft
                    .map(|ft| format_altitude(ft, units))
                    .unwrap_or_else(|| "—".to_string()),
                data_color,
            );
            field_row(
                ui,
                &palette,
                "Speed",
                &aircraft
                    .ground_speed_kt
                    .map(|kt| format!("{kt:.0} kt"))
                    .unwrap_or_else(|| "—".to_string()),
                data_color,
            );
            field_row(
                ui,
                &palette,
                "Heading",
                &aircraft
                    .heading_deg
                    .map(|h| format!("{h:.0}°"))
                    .unwrap_or_else(|| "—".to_string()),
                data_color,
            );
            field_row(
                ui,
                &palette,
                "Vertical speed",
                &aircraft
                    .vertical_speed_fpm
                    .map(|v| format!("{v:.0} fpm"))
                    .unwrap_or_else(|| "—".to_string()),
                data_color,
            );

            let eta = domain::eta_overhead_minutes(aircraft, observer_latitude, observer_longitude);
            field_row(ui, &palette, "ETA overhead", &format_eta(eta), data_color);

            let data_age = domain::data_age_seconds(aircraft);
            field_row(
                ui,
                &palette,
                "Data Age",
                &format_data_age(data_age),
                data_color,
            );

            // No photo section (AC #4) -- no data source exists anywhere.
            // No Confidence badge (Story 3.2) -- not this story's job.
        });

    close_clicked
}

/// Formats a distance in km per the Imperial/Metric units toggle (Epic 4,
/// FR22) -- same conversion/direction reasoning as `main_list.rs`'s/
/// `compass.rs`'s identical helper.
fn format_distance(distance_km: f64, units: Units) -> String {
    match units {
        Units::Imperial => format!("{:.1} mi", domain::km_to_mi(distance_km)),
        Units::Metric => format!("{distance_km:.1} km"),
    }
}

/// Formats an altitude in feet per the Imperial/Metric units toggle -- same
/// conversion/direction reasoning as `main_list.rs`'s identical helper.
fn format_altitude(altitude_ft: f64, units: Units) -> String {
    match units {
        Units::Imperial => format!("{altitude_ft:.0} ft"),
        Units::Metric => format!("{:.0} m", domain::ft_to_m(altitude_ft)),
    }
}

/// Field value text color -- extracted as a pure function (review patch,
/// Story 3.5) so a regression in the dimming swap has a direct unit test to
/// catch it, same "extract for testability" precedent `compass::marker_style`
/// / `main_list::dimmed_ink_color` already established, rather than only the
/// `render_does_not_panic_when_dimmed` smoke test covering this.
fn dimmed_ink_color(dimmed: bool, palette: &theme::Palette) -> egui::Color32 {
    if dimmed {
        palette.ink_secondary
    } else {
        palette.ink_primary
    }
}

fn field_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    label: &str,
    value: &str,
    value_color: egui::Color32,
) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(label)
                .font(theme::font_id_ui())
                .color(palette.ink_secondary),
        );
        ui.label(
            egui::RichText::new(value)
                .font(theme::font_id_data())
                .color(value_color),
        );
    });
}

/// Formats minutes-until-overhead as a short human string, or `"—"` when
/// the aircraft isn't approaching (AC #5 -- no nonsensical negative/
/// infinite value).
fn format_eta(eta_minutes: Option<f64>) -> String {
    match eta_minutes {
        Some(minutes) if minutes < 60.0 => format!("{minutes:.1} min"),
        Some(minutes) => format!("{:.1} hr", minutes / 60.0),
        None => "—".to_string(),
    }
}

/// Formats an elevation angle as `"{deg}°"`, or `"—"` when unavailable
/// (missing aircraft altitude) -- same shape as `format_eta`/`format_data_age`.
fn format_elevation(elevation_deg: Option<f64>) -> String {
    match elevation_deg {
        Some(elevation) => format!("{elevation:.0}°"),
        None => "—".to_string(),
    }
}

/// Formats elapsed seconds as a short human string (e.g. `"12s ago"`,
/// `"3m ago"`, `"2h ago"`).
fn format_data_age(seconds: f64) -> String {
    if seconds < 60.0 {
        format!("{seconds:.0}s ago")
    } else if seconds < 3600.0 {
        format!("{:.0}m ago", seconds / 60.0)
    } else {
        format!("{:.0}h ago", seconds / 3600.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::NormalizedAircraft;

    fn sample_ranked(icao_hex: &str) -> RankedAircraft {
        RankedAircraft {
            aircraft: NormalizedAircraft {
                icao_hex: icao_hex.to_string(),
                callsign: Some("UAL123".to_string()),
                registration: Some("N12345".to_string()),
                aircraft_type: Some("B738".to_string()),
                manufacturer: None,
                operator: None,
                origin: None,
                destination: None,
                airline: None,
                latitude: 0.05,
                longitude: 0.0,
                altitude_ft: Some(10_000.0),
                ground_speed_kt: Some(300.0),
                vertical_speed_fpm: Some(-64.0),
                heading_deg: Some(180.0),
                squawk: None,
                category: None,
                data_timestamp: chrono::Utc::now(),
            },
            distance_km: 5.5,
            bearing_deg: 0.0,
            visibility_score: 0.5,
            prediction: None,
        }
    }

    fn sample_ranked_with_prediction(icao_hex: &str) -> RankedAircraft {
        RankedAircraft {
            prediction: Some(domain::Prediction {
                predicted_latitude: 0.05,
                predicted_longitude: 0.0,
                confidence: domain::PredictionConfidence::Medium,
            }),
            ..sample_ranked(icao_hex)
        }
    }

    #[test]
    fn format_eta_renders_minutes_under_an_hour() {
        assert_eq!(format_eta(Some(4.2)), "4.2 min");
    }

    #[test]
    fn format_eta_renders_hours_over_sixty_minutes() {
        assert_eq!(format_eta(Some(125.0)), "2.1 hr");
    }

    #[test]
    fn format_eta_renders_dash_when_not_approaching() {
        assert_eq!(format_eta(None), "—");
    }

    #[test]
    fn format_data_age_renders_seconds_minutes_hours() {
        assert_eq!(format_data_age(12.0), "12s ago");
        assert_eq!(format_data_age(180.0), "3m ago");
        assert_eq!(format_data_age(7200.0), "2h ago");
    }

    #[test]
    fn dimmed_ink_color_swaps_ink_primary_for_ink_secondary_only_when_dimmed() {
        let palette = theme::Palette::for_theme(true);
        assert_eq!(dimmed_ink_color(false, &palette), palette.ink_primary);
        assert_eq!(dimmed_ink_color(true, &palette), palette.ink_secondary);
        assert_ne!(dimmed_ink_color(true, &palette), palette.ink_primary);
    }

    #[test]
    fn format_altitude_switches_unit_and_conversion_with_the_toggle() {
        assert_eq!(format_altitude(10_000.0, Units::Imperial), "10000 ft");
        assert_eq!(format_altitude(10_000.0, Units::Metric), "3048 m");
    }

    #[test]
    fn format_distance_switches_unit_and_conversion_with_the_toggle() {
        assert_eq!(format_distance(10.0, Units::Metric), "10.0 km");
        assert_eq!(format_distance(10.0, Units::Imperial), "6.2 mi");
    }

    #[test]
    fn render_does_not_panic() {
        let ranked = sample_ranked("abc123");
        egui::__run_test_ui(|ui| {
            let _ = render(
                ui,
                true,
                &ranked,
                0.0,
                0.0,
                Some(0.0),
                false,
                Units::Imperial,
            );
        });
    }

    #[test]
    fn render_does_not_panic_with_a_prediction() {
        let ranked = sample_ranked_with_prediction("abc123");
        for dark_mode in [true, false] {
            egui::__run_test_ui(|ui| {
                let _ = render(
                    ui,
                    dark_mode,
                    &ranked,
                    0.0,
                    0.0,
                    Some(0.0),
                    false,
                    Units::Imperial,
                );
            });
        }
    }

    #[test]
    fn render_does_not_panic_when_dimmed() {
        let ranked = sample_ranked_with_prediction("abc123");
        egui::__run_test_ui(|ui| {
            let _ = render(
                ui,
                true,
                &ranked,
                0.0,
                0.0,
                Some(0.0),
                true,
                Units::Imperial,
            );
        });
    }
}
