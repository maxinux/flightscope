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
use crate::domain::{self, NormalizedAircraft};

use super::confidence_badge;
use super::direction_callout;
use super::theme;
use crate::app::{AircraftMetadata, RankedAircraft, Route};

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
    route: Option<&Route>,
    metadata: Option<&AircraftMetadata>,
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

            // Registration/Manufacturer/Type prefer the live feed's own
            // field, falling back to Story 7.1's resolved `AircraftMetadata`
            // only when the live feed didn't supply one (AC #2) -- never an
            // override, since the live value is fresher whenever present.
            field_row(
                ui,
                &palette,
                "Registration",
                resolved_registration(aircraft, metadata),
                data_color,
            );
            field_row(
                ui,
                &palette,
                "Manufacturer",
                resolved_manufacturer(aircraft, metadata),
                data_color,
            );
            field_row(
                ui,
                &palette,
                "Type",
                resolved_aircraft_type(aircraft, metadata),
                data_color,
            );
            // Owner and Operator are merged into a single row (AC #3) --
            // `adsbdb.com`'s resolved metadata exposes only one "registered
            // owner" concept, not two distinct ones, and there is no live-feed
            // equivalent to prefer (Story 1.3: `aircraft.operator` is always
            // `None`), so this is a straight replacement, not a fallback chain.
            field_row(
                ui,
                &palette,
                "Operator / Owner",
                resolved_operator_owner(metadata),
                data_color,
            );

            // Route reads the resolved `Route` (AC #4) -- `aircraft.origin`/
            // `destination` are permanently `None` (Story 1.3), so that dead
            // read is gone, not left in place alongside this fix.
            let route_text = resolved_route_text(route);
            field_row(ui, &palette, "Route", &route_text, data_color);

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

/// Registration/Manufacturer/Type fallback logic (Story 7.2, AC #2),
/// extracted as pure functions -- same "extract for testability" precedent
/// `dimmed_ink_color` already established -- so the fallback-not-override
/// rule has a direct unit test, rather than only a render-smoke-test
/// covering it.
///
/// `pub(super)` so `ui/fids.rs` can reuse this exact fallback logic for its
/// board entry's "Registration" field, same "widen visibility for
/// cross-module reuse" precedent `resolved_manufacturer`/
/// `resolved_aircraft_type`/`resolved_route_text` already established.
pub(super) fn resolved_registration<'a>(
    aircraft: &'a NormalizedAircraft,
    metadata: Option<&'a AircraftMetadata>,
) -> &'a str {
    // Review patch: an empty string (e.g. ADS-B Exchange's `r`/`t` fields
    // pass through unfiltered, unlike `callsign`) is treated the same as
    // missing -- otherwise a blank live-feed value would win the `.or_else`
    // and render as a blank cell instead of falling back to the resolved
    // metadata or showing "—".
    aircraft
        .registration
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| metadata.map(|m| m.registration.as_str()))
        .unwrap_or("—")
}

/// `pub(super)` (Story 7.4) so `ui/fids.rs` can reuse this exact fallback
/// logic for its board entry's "manufacturer where resolved" field instead
/// of duplicating it -- the same "widen visibility for cross-module reuse"
/// precedent `resolved_aircraft_type`/`resolved_route_text` already
/// established.
pub(super) fn resolved_manufacturer<'a>(
    aircraft: &'a NormalizedAircraft,
    metadata: Option<&'a AircraftMetadata>,
) -> &'a str {
    aircraft
        .manufacturer
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| metadata.and_then(|m| m.manufacturer.as_deref()))
        .unwrap_or("—")
}

/// `pub(super)` (Story 7.3) so `ui/main_list.rs` can reuse this exact
/// fallback logic for its own identity-line "Type" portion instead of
/// duplicating it -- the same "widen visibility for cross-module reuse"
/// precedent `dimmed_ink_color`/`format_distance` already established in
/// `main_list.rs` itself, applied here in the other direction.
pub(super) fn resolved_aircraft_type<'a>(
    aircraft: &'a NormalizedAircraft,
    metadata: Option<&'a AircraftMetadata>,
) -> &'a str {
    aircraft
        .aircraft_type
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| metadata.and_then(|m| m.icao_type.as_deref()))
        .unwrap_or("—")
}

/// Owner/Operator merge (Story 7.2, AC #3) -- `adsbdb.com`'s resolved
/// metadata exposes only one "registered owner" concept, not two distinct
/// ones, and there is no live-feed equivalent to prefer (Story 1.3:
/// `aircraft.operator` is always `None`), so this is a straight replacement,
/// not a fallback chain.
fn resolved_operator_owner(metadata: Option<&AircraftMetadata>) -> &str {
    metadata
        .and_then(|m| m.registered_owner.as_deref())
        .unwrap_or("—")
}

/// Route field text (AC #4), extracted as a pure function for the same
/// "extract for testability" reason as `resolved_registration`/etc. above --
/// review patch: this logic used to be inlined directly in `render`, so its
/// own regression test couldn't actually exercise `render`'s real behavior.
/// `pub(super)` (Story 7.3) so `ui/main_list.rs` can reuse this exact
/// function instead of a second, verbatim-duplicated copy -- the same
/// "widen visibility for cross-module reuse" precedent `resolved_aircraft_type`
/// already established one function above.
pub(super) fn resolved_route_text(route: Option<&Route>) -> String {
    // Review patch: an empty ICAO code (the type permits it; no adapter this
    // codebase ships is known to produce one, but nothing enforces it at
    // the type level) is treated the same as missing -- otherwise
    // `format_route`'s `(Some, Some)` branch would render a blank half of
    // the route (e.g. " → KORD") instead of its own "—" fallback.
    domain::format_route(
        route
            .map(|r| r.origin_icao.as_str())
            .filter(|s| !s.is_empty()),
        route
            .map(|r| r.destination_icao.as_str())
            .filter(|s| !s.is_empty()),
    )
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
                None,
                None,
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
                    None,
                    None,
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
                None,
                None,
            );
        });
    }

    fn sample_metadata() -> AircraftMetadata {
        AircraftMetadata {
            registration: "N67890".to_string(),
            type_description: Some("A330 202".to_string()),
            icao_type: Some("A332".to_string()),
            manufacturer: Some("Airbus".to_string()),
            registered_owner: Some("Sample Airlines".to_string()),
            photo_url: None,
        }
    }

    fn sample_route() -> Route {
        Route {
            origin_icao: "PANC".to_string(),
            origin_iata: Some("ANC".to_string()),
            origin_name: "Ted Stevens Anchorage International Airport".to_string(),
            destination_icao: "KORD".to_string(),
            destination_iata: Some("ORD".to_string()),
            destination_name: "Chicago O'Hare International Airport".to_string(),
            airline_name: Some("United Airlines".to_string()),
            airline_iata: Some("UA".to_string()),
            airline_icao: Some("UAL".to_string()),
        }
    }

    #[test]
    fn registration_prefers_the_live_feed_value_over_resolved_metadata() {
        let mut ranked = sample_ranked("abc123");
        ranked.aircraft.registration = Some("N12345".to_string());
        let metadata = sample_metadata();
        assert_eq!(
            resolved_registration(&ranked.aircraft, Some(&metadata)),
            "N12345",
            "the live feed's own value must win over the resolved metadata's, since it's fresher"
        );
    }

    #[test]
    fn registration_falls_back_to_resolved_metadata_when_the_live_feed_has_none() {
        let mut ranked = sample_ranked("abc123");
        ranked.aircraft.registration = None;
        let metadata = sample_metadata();
        assert_eq!(
            resolved_registration(&ranked.aircraft, Some(&metadata)),
            "N67890"
        );
    }

    #[test]
    fn registration_shows_a_dash_when_neither_the_live_feed_nor_metadata_have_it() {
        let mut ranked = sample_ranked("abc123");
        ranked.aircraft.registration = None;
        assert_eq!(resolved_registration(&ranked.aircraft, None), "—");
    }

    #[test]
    fn registration_treats_an_empty_live_feed_value_as_missing_and_falls_back_to_metadata() {
        // ADS-B Exchange's `r`/`t` fields pass through unfiltered (unlike
        // `callsign`), so an empty string is a real possibility, not just a
        // theoretical one -- it must fall back the same way `None` does,
        // not win the `.or_else` and render blank.
        let mut ranked = sample_ranked("abc123");
        ranked.aircraft.registration = Some(String::new());
        let metadata = sample_metadata();
        assert_eq!(
            resolved_registration(&ranked.aircraft, Some(&metadata)),
            "N67890"
        );
        assert_eq!(resolved_registration(&ranked.aircraft, None), "—");
    }

    #[test]
    fn type_field_falls_back_to_icao_type_not_type_description() {
        let mut ranked = sample_ranked("abc123");
        ranked.aircraft.aircraft_type = None;
        let metadata = sample_metadata();
        let fallback = resolved_aircraft_type(&ranked.aircraft, Some(&metadata));
        assert_eq!(fallback, "A332");
        assert_ne!(fallback, metadata.type_description.as_deref().unwrap());
    }

    #[test]
    fn type_field_prefers_the_live_feed_value_over_resolved_metadata() {
        let mut ranked = sample_ranked("abc123");
        ranked.aircraft.aircraft_type = Some("B738".to_string());
        let metadata = sample_metadata();
        assert_eq!(
            resolved_aircraft_type(&ranked.aircraft, Some(&metadata)),
            "B738"
        );
    }

    #[test]
    fn manufacturer_falls_back_to_resolved_metadata_when_the_live_feed_has_none() {
        let ranked = sample_ranked("abc123"); // aircraft.manufacturer is always None
        let metadata = sample_metadata();
        assert_eq!(
            resolved_manufacturer(&ranked.aircraft, Some(&metadata)),
            "Airbus"
        );
        assert_eq!(resolved_manufacturer(&ranked.aircraft, None), "—");
    }

    #[test]
    fn operator_owner_row_shows_the_resolved_registered_owner_or_a_dash() {
        let metadata = sample_metadata();
        assert_eq!(resolved_operator_owner(Some(&metadata)), "Sample Airlines");
        assert_eq!(resolved_operator_owner(None), "—");
    }

    #[test]
    fn route_field_uses_the_resolved_route_not_the_dead_aircraft_origin_destination_fields() {
        // Calls the exact same `resolved_route_text` function `render` calls
        // (review patch -- previously this test re-implemented the
        // formatting inline via a direct `domain::format_route` call, which
        // could keep passing even if `render` silently stopped using the
        // `route` parameter and reverted to reading `aircraft.origin`/
        // `destination` internally).
        let route = sample_route();
        let route_text = resolved_route_text(Some(&route));
        assert_eq!(route_text, "PANC → KORD");
        assert_ne!(route_text, "DEAD1 → DEAD2");
    }

    #[test]
    fn route_field_shows_a_dash_when_no_route_has_resolved() {
        assert_eq!(resolved_route_text(None), "—");
    }

    #[test]
    fn render_does_not_panic_with_the_dead_origin_destination_fields_set_and_a_real_route() {
        // Deliberately set even though no real provider ever populates
        // these (Story 1.3) -- proves rendering with a resolved route
        // alongside stale dead fields doesn't panic.
        let mut ranked = sample_ranked("abc123");
        ranked.aircraft.origin = Some("DEAD1".to_string());
        ranked.aircraft.destination = Some("DEAD2".to_string());
        let route = sample_route();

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
                Some(&route),
                None,
            );
        });
    }
}
