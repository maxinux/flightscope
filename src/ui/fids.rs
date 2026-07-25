//! FIDS Top-5 Flight Board (Epic 6, Story 6.2) -- a departures-board-style
//! view of the top 5 nearby aircraft by Visibility Score, each with its
//! resolved route (Story 6.1) where one is available.
//!
//! Display-only: unlike Main List/Compass View, FIDS rows have no click/
//! selection handling and no row-position resort animation -- no AC for
//! this story asks for either, and this is a deliberate, disclosed scope
//! boundary, not an oversight.

use std::collections::HashMap;

use eframe::egui;

use crate::app::{self, AircraftWithPrediction, ObserverLocationState, RankedAircraft, Route};
use crate::config::Units;
use crate::domain;

use super::main_list;
use super::theme;

/// Pairs each of the top `app::FIDS_TOP_N` ranked aircraft with its
/// resolved route, if any is currently published (Story 6.2, AC #2).
/// Extracted as its own pure function (same "extract for testability"
/// precedent `main_list.rs`'s `dimmed_ink_color` already established) so the
/// join logic has a direct unit test independent of egui.
pub(super) fn fids_rows<'a>(
    ranked: &'a [RankedAircraft],
    top_routes: &'a HashMap<String, Route>,
) -> Vec<(&'a RankedAircraft, Option<&'a Route>)> {
    ranked
        .iter()
        .take(app::FIDS_TOP_N)
        .map(|entry| (entry, top_routes.get(&entry.aircraft.icao_hex)))
        .collect()
}

/// Renders the FIDS body inside `ui`. Same `Pending`/`Failed`/empty-state
/// handling as `main_list::render`/`compass::render`, reusing their state
/// renderers directly rather than duplicating them.
#[allow(clippy::too_many_arguments)] // each parameter is independently justified above; a params-struct wrapper isn't warranted by this story's scope (same precedent as app::start_polling / main_list::render)
pub fn render(
    ui: &mut egui::Ui,
    dark_mode: bool,
    aircraft_snapshot: &[AircraftWithPrediction],
    observer_location: &ObserverLocationState,
    detection_radius_km: f64,
    top_routes: &HashMap<String, Route>,
    dimmed: bool,
    units: Units,
) {
    let palette = theme::Palette::for_theme(dark_mode);

    let observer = match observer_location {
        ObserverLocationState::Pending => {
            main_list::render_loading_state(ui, &palette);
            return;
        }
        ObserverLocationState::Failed => {
            main_list::render_location_unavailable_state(ui, &palette);
            return;
        }
        ObserverLocationState::Resolved(observer) => observer,
    };

    let ranked = app::ranked_aircraft(
        aircraft_snapshot,
        observer.latitude,
        observer.longitude,
        detection_radius_km,
    );

    if ranked.is_empty() {
        main_list::render_empty_state(ui, &palette, detection_radius_km);
        return;
    }

    for (entry, route) in fids_rows(&ranked, top_routes) {
        render_row(ui, &palette, entry, route, dimmed, units);
        ui.add_space(theme::spacing::LIST_ROW_GAP);
    }
}

/// Formats a distance in km per the Imperial/Metric units toggle -- same
/// conversion/direction reasoning as `main_list.rs`'s identical helper.
fn format_distance(distance_km: f64, units: Units) -> String {
    match units {
        Units::Imperial => format!("{:.1} mi", domain::km_to_mi(distance_km)),
        Units::Metric => format!("{distance_km:.1} km"),
    }
}

fn render_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    entry: &RankedAircraft,
    route: Option<&Route>,
    dimmed: bool,
    units: Units,
) {
    let callsign_color = main_list::dimmed_ink_color(dimmed, palette);
    egui::Frame::new()
        .fill(palette.surface_raised)
        .corner_radius(theme::rounding::SM)
        .inner_margin(egui::Margin::symmetric(
            theme::spacing::S4 as i8,
            theme::spacing::S3 as i8,
        ))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(entry.aircraft.callsign.as_deref().unwrap_or("—"))
                            .font(theme::font_id_data())
                            .color(callsign_color),
                    );

                    let aircraft_type = entry.aircraft.aircraft_type.as_deref().unwrap_or("—");
                    ui.label(
                        egui::RichText::new(aircraft_type)
                            .font(theme::font_id_ui())
                            .color(palette.ink_secondary),
                    );
                });

                ui.add_space(theme::spacing::S4);
                ui.label(
                    egui::RichText::new(format_distance(entry.distance_km, units))
                        .font(theme::font_id_ui())
                        .color(palette.ink_secondary),
                );

                ui.add_space(theme::spacing::S4);
                ui.label(
                    egui::RichText::new(format!(
                        "{} {:.0}°",
                        domain::compass_abbreviation(entry.bearing_deg),
                        entry.bearing_deg
                    ))
                    .font(theme::font_id_ui())
                    .color(palette.ink_secondary),
                );

                ui.add_space(theme::spacing::S4);
                // The route is this view's headline datum (the whole reason
                // Epic 6 exists) -- rendered in `accent_amber`, DESIGN.md's
                // "eye should land here first" signal color, same treatment
                // reserved elsewhere for primary/top-ranked content. Persists
                // through `dimmed` (unlike `ink_primary`/`ink_secondary`),
                // matching `confidence_badge.rs`'s own established precedent
                // that accent colors are untouched by dimming.
                let route_text = domain::format_route(
                    route.map(|r| r.origin_icao.as_str()),
                    route.map(|r| r.destination_icao.as_str()),
                );
                ui.label(
                    egui::RichText::new(route_text)
                        .font(theme::font_id_data())
                        .color(palette.accent_amber),
                );
            });
        });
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
                registration: None,
                aircraft_type: Some("B738".to_string()),
                manufacturer: None,
                operator: None,
                origin: None,
                destination: None,
                airline: None,
                latitude: 0.0,
                longitude: 0.0,
                altitude_ft: Some(10_000.0),
                ground_speed_kt: None,
                vertical_speed_fpm: None,
                heading_deg: None,
                squawk: None,
                category: None,
                data_timestamp: chrono::Utc::now(),
            },
            distance_km: 10.0,
            bearing_deg: 90.0,
            visibility_score: 0.5,
            prediction: None,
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
        }
    }

    #[test]
    fn fids_rows_pairs_each_entry_with_its_resolved_route_when_present() {
        let ranked = vec![sample_ranked("abc123")];
        let mut top_routes = HashMap::new();
        top_routes.insert("abc123".to_string(), sample_route());

        let rows = fids_rows(&ranked, &top_routes);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1, Some(&sample_route()));
    }

    #[test]
    fn fids_rows_pairs_an_unresolved_entry_with_none() {
        let ranked = vec![sample_ranked("abc123")];
        let top_routes = HashMap::new();

        let rows = fids_rows(&ranked, &top_routes);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1, None);
    }

    #[test]
    fn fids_rows_takes_at_most_fids_top_n_even_with_more_ranked_aircraft() {
        let ranked: Vec<RankedAircraft> = (0..(app::FIDS_TOP_N + 2))
            .map(|i| sample_ranked(&format!("ac{i}")))
            .collect();
        let top_routes = HashMap::new();

        let rows = fids_rows(&ranked, &top_routes);
        assert_eq!(rows.len(), app::FIDS_TOP_N);
    }

    #[test]
    fn fids_rows_with_fewer_than_fids_top_n_returns_all_of_them() {
        let ranked = vec![sample_ranked("abc123"), sample_ranked("def456")];
        let top_routes = HashMap::new();

        let rows = fids_rows(&ranked, &top_routes);
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn render_does_not_panic_for_any_state() {
        use crate::app::Location;

        let resolved = ObserverLocationState::Resolved(Location {
            latitude: 0.0,
            longitude: 0.0,
            altitude_m: None,
        });
        let aircraft = NormalizedAircraft {
            icao_hex: "abc123".to_string(),
            callsign: Some("UAL123".to_string()),
            registration: None,
            aircraft_type: Some("B738".to_string()),
            manufacturer: None,
            operator: None,
            origin: None,
            destination: None,
            airline: None,
            latitude: 0.05,
            longitude: 0.0,
            altitude_ft: Some(10_000.0),
            ground_speed_kt: None,
            vertical_speed_fpm: None,
            heading_deg: None,
            squawk: None,
            category: None,
            data_timestamp: chrono::Utc::now(),
        };
        let snapshot = vec![AircraftWithPrediction {
            aircraft,
            prediction: None,
        }];
        let mut with_route = HashMap::new();
        with_route.insert("abc123".to_string(), sample_route());
        let without_route = HashMap::new();

        let cases: [(
            Vec<AircraftWithPrediction>,
            ObserverLocationState,
            &HashMap<String, Route>,
        ); 5] = [
            (Vec::new(), ObserverLocationState::Pending, &without_route),
            (Vec::new(), ObserverLocationState::Failed, &without_route),
            (Vec::new(), resolved.clone(), &without_route), // Empty state
            (snapshot.clone(), resolved.clone(), &without_route), // Populated, route unresolved
            (snapshot, resolved, &with_route),              // Populated, route resolved
        ];

        for dark_mode in [true, false] {
            for dimmed in [true, false] {
                for (snapshot, state, top_routes) in &cases {
                    egui::__run_test_ui(|ui| {
                        render(
                            ui,
                            dark_mode,
                            snapshot,
                            state,
                            50.0,
                            top_routes,
                            dimmed,
                            Units::Imperial,
                        );
                    });
                }
            }
        }
    }
}
