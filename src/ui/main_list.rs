//! The Main List: nearby aircraft ranked by Visibility Score (FR1, FR2).
//!
//! `app::ranked_aircraft` (relocated there in Story 6.2 so `app/`'s poll
//! cycle can compute it too, AD-1) is the testable core -- filtering,
//! distance/bearing/score computation, and sorting are pure and unit-tested
//! without touching egui at all. Row rendering can't be meaningfully unit
//! tested, same carve-out every prior story gave its own untestable seam
//! (Geoclue's D-Bus I/O, ADS-B Exchange's live HTTP call) -- verified
//! manually instead.

use std::collections::HashMap;

use eframe::egui;

// Depends on `app/`'s public API, not `ports::Location` directly (AD-1).
use crate::app::{
    self, AircraftMetadata, AircraftWithPrediction, ObserverLocationState, RankedAircraft, Route,
};
use crate::config::Units;
use crate::domain;

use super::confidence_badge;
use super::detail::{resolved_aircraft_type, resolved_route_text};
use super::direction_callout;
use super::theme;

/// Fixed per-row height used both to lay out the list and to animate each
/// row's position when sort order changes (AC #4).
const ROW_HEIGHT: f32 = 56.0;
/// Short, unobtrusive ease -- EXPERIENCE.md flags exact timing as
/// unspecified implementation detail ("direction (animate, don't snap) is a
/// UX decision, exact timing is implementation detail").
const RESORT_ANIMATION_SECONDS: f32 = 0.25;

/// Renders the Main List body inside `ui`. `Pending` is the Loading state;
/// `Failed` is a distinct "location unavailable" state (not indistinguishable
/// from "still loading" -- see `ObserverLocationState`'s own doc comment);
/// `Resolved` with zero `ranked_aircraft` results is the Empty state (AC #5).
///
/// `top_routes`/`resolved_metadata` (Story 7.3) are read-only, keyed by
/// `icao_hex` -- **not** one entry per row in `ranked`. Despite the
/// `top_routes` name, both maps cover a bounded resolution set `app/`'s poll
/// cycle computes each cycle (the top `FIDS_TOP_N` aircraft by Visibility
/// Score, plus the currently-selected aircraft if it's outside that set,
/// Story 7.2's own widening) -- an aircraft further down the list with no
/// entry in either map is expected, not a bug, and its identity line simply
/// keeps showing "—" for whatever's unresolved (AC #3).
///
/// Returns the `icao_hex` of a row clicked *this frame* (Story 1.5's
/// click-to-open-Detail trigger), or `None` on every other frame.
#[allow(clippy::too_many_arguments)] // each parameter is independently justified above (including `top_routes`/`resolved_metadata`, Story 7.3, documented above); a params-struct wrapper isn't warranted by this story's scope (same precedent as app::start_polling)
pub fn render(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    dark_mode: bool,
    aircraft_snapshot: &[AircraftWithPrediction],
    observer_location: &ObserverLocationState,
    detection_radius_km: f64,
    selected_icao_hex: Option<&str>,
    dimmed: bool,
    units: Units,
    top_routes: &HashMap<String, Route>,
    resolved_metadata: &HashMap<String, AircraftMetadata>,
) -> Option<String> {
    let palette = theme::Palette::for_theme(dark_mode);

    let observer = match observer_location {
        ObserverLocationState::Pending => {
            render_loading_state(ui, &palette);
            return None;
        }
        ObserverLocationState::Failed => {
            render_location_unavailable_state(ui, &palette);
            return None;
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
        render_empty_state(ui, &palette, detection_radius_km);
        return None;
    }

    let the_one_hex = the_one_icao_hex(&ranked, selected_icao_hex);
    let the_one = ranked
        .iter()
        .find(|entry| entry.aircraft.icao_hex == the_one_hex)
        .unwrap_or(&ranked[0]);
    render_top_ranked_callout(
        ui,
        &palette,
        the_one,
        observer.altitude_m,
        top_routes.get(&the_one.aircraft.icao_hex),
        resolved_metadata.get(&the_one.aircraft.icao_hex),
    );
    ui.add_space(theme::spacing::S3);

    let total_height = ranked.len() as f32 * ROW_HEIGHT;
    let (container_rect, _response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), total_height),
        egui::Sense::hover(),
    );

    let mut clicked_hex: Option<String> = None;

    for (index, entry) in ranked.iter().enumerate() {
        // Animate each row's vertical position toward its current
        // sort-order slot -- keyed by ICAO hex so a given aircraft keeps its
        // own animation state as other rows' indices shift around it --
        // rather than snapping instantly when Visibility Score changes
        // between refresh cycles.
        let target_y = index as f32 * ROW_HEIGHT;
        let animated_y = ctx.animate_value_with_time(
            egui::Id::new(("main_list_row_y", entry.aircraft.icao_hex.as_str())),
            target_y,
            RESORT_ANIMATION_SECONDS,
        );
        let row_rect = egui::Rect::from_min_size(
            container_rect.min + egui::vec2(0.0, animated_y),
            egui::vec2(
                container_rect.width(),
                ROW_HEIGHT - theme::spacing::LIST_ROW_GAP,
            ),
        );

        // Click sensing wraps around `render_row`'s own drawing code rather
        // than living inside it -- `row_rect` and per-row identity already
        // live here in the loop.
        let row_response = ui.interact(
            row_rect,
            egui::Id::new(("main_list_row_click", entry.aircraft.icao_hex.as_str())),
            egui::Sense::click(),
        );
        if row_response.clicked() {
            clicked_hex = Some(entry.aircraft.icao_hex.clone());
        }

        let route = top_routes.get(&entry.aircraft.icao_hex);
        let metadata = resolved_metadata.get(&entry.aircraft.icao_hex);
        ui.scope_builder(egui::UiBuilder::new().max_rect(row_rect), |ui| {
            render_row(ui, &palette, entry, dimmed, units, route, metadata);
        });
    }

    clicked_hex
}

/// Resolves which aircraft is "the one": the explicitly selected one if
/// it's still present in `ranked`, otherwise the top-ranked (index 0,
/// already sorted descending by Visibility Score) one. Shared by this
/// module's own Direction Assistance callout and `compass.rs`'s marker
/// coloring so the two surfaces can't drift out of sync on which aircraft
/// that is (Story 2.2 review: they previously disagreed, since this
/// module's callout used to ignore selection entirely). `ranked` must be
/// non-empty -- callers already return early when it's empty.
pub(super) fn the_one_icao_hex<'a>(
    ranked: &'a [RankedAircraft],
    selected_icao_hex: Option<&'a str>,
) -> &'a str {
    selected_icao_hex
        .filter(|hex| ranked.iter().any(|entry| entry.aircraft.icao_hex == *hex))
        .unwrap_or(ranked[0].aircraft.icao_hex.as_str())
}

/// Forces a `RankedAircraft`'s `Prediction.confidence` (if present) to
/// `Low` -- used by `ui/mod.rs` (Story 3.5, AC #4) when the selected
/// aircraft has dropped out of the live feed and Aircraft Detail is
/// showing its last-known, frozen data: confidence falls to `Low` as a
/// direct, immediate consequence of no longer being live, not a gradual
/// decay. Position/bearing/distance and every other field are left exactly
/// as retained -- "last-known data" means frozen, not re-projected.
/// A no-op when `prediction` is `None`.
pub(super) fn with_confidence_forced_to_low(mut ranked: RankedAircraft) -> RankedAircraft {
    if let Some(prediction) = &mut ranked.prediction {
        prediction.confidence = domain::PredictionConfidence::Low;
    }
    ranked
}

/// Persistent Direction Assistance callout for "the one" aircraft (FR-12)
/// -- the selected aircraft if any, otherwise the top-ranked one (see
/// `the_one_icao_hex`). "Persistent" means always-rendered without a
/// click, not pinned above the scroll viewport (story Dev Notes' explicit
/// resolution of that ambiguous EXPERIENCE.md term). Reuses `ranked` -- the
/// `Vec` `render` already computed -- no second `ranked_aircraft` call.
fn render_top_ranked_callout(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    top_ranked: &RankedAircraft,
    observer_altitude_m: Option<f64>,
    route: Option<&Route>,
    metadata: Option<&AircraftMetadata>,
) {
    let elevation = domain::elevation_deg(
        observer_altitude_m,
        top_ranked.aircraft.altitude_ft,
        top_ranked.distance_km,
    );
    let identity_line = top_ranked_identity_line(top_ranked, route, metadata);

    direction_callout::render(
        ui,
        palette,
        top_ranked.bearing_deg,
        elevation,
        "Direction Assistance · Top Ranked",
        Some(&identity_line),
    );
    if let Some(prediction) = &top_ranked.prediction {
        ui.add_space(theme::spacing::S1);
        confidence_badge::render(ui, palette, prediction.confidence);
    }
}

pub(super) fn render_loading_state(ui: &mut egui::Ui, palette: &theme::Palette) {
    // Brief skeleton-row placeholders, no spinner/logo splash -- PRD's <2s
    // cold-start target makes a heavy loading state more noticeable than
    // the load itself (EXPERIENCE.md State Patterns).
    for _ in 0..3 {
        let (rect, _response) = ui.allocate_exact_size(
            egui::vec2(
                ui.available_width(),
                ROW_HEIGHT - theme::spacing::LIST_ROW_GAP,
            ),
            egui::Sense::hover(),
        );
        ui.painter()
            .rect_filled(rect, theme::rounding::SM, palette.surface_raised);
        ui.add_space(theme::spacing::LIST_ROW_GAP);
    }
}

pub(super) fn render_location_unavailable_state(ui: &mut egui::Ui, palette: &theme::Palette) {
    ui.add_space(theme::spacing::S4);
    ui.label(
        egui::RichText::new(
            "Could not determine your location. Check your location settings, or set one manually in the config file.",
        )
        .font(theme::font_id_ui())
        .color(palette.ink_secondary),
    );
}

pub(super) fn render_empty_state(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    detection_radius_km: f64,
) {
    ui.add_space(theme::spacing::S4);
    ui.label(
        egui::RichText::new(format!("No aircraft within {detection_radius_km} km."))
            .font(theme::font_id_ui())
            .color(palette.ink_secondary),
    );
}

/// Row callsign text color -- extracted as a pure function (review patch,
/// Story 3.5) so a regression in the dimming swap has a direct unit test to
/// catch it, same "extract for testability" precedent `compass::marker_style`
/// already established, rather than only the `render_does_not_panic_when_dimmed`
/// smoke test covering this. `pub(super)` (Story 6.2) so `ui/fids.rs` can
/// reuse it too, rather than a third duplicate of this same 4-line swap.
pub(super) fn dimmed_ink_color(dimmed: bool, palette: &theme::Palette) -> egui::Color32 {
    if dimmed {
        palette.ink_secondary
    } else {
        palette.ink_primary
    }
}

/// Formats an altitude in feet per the Imperial/Metric units toggle (Epic
/// 4, FR22) -- altitude is stored internally in feet
/// (`NormalizedAircraft.altitude_ft`), so Imperial uses it as-is and Metric
/// converts via `domain::ft_to_m`. `pub(super)` so `ui/fids.rs` can reuse
/// it too, same reasoning as `format_distance` just below.
pub(super) fn format_altitude(altitude_ft: f64, units: Units) -> String {
    match units {
        Units::Imperial => format!("{altitude_ft:.0} ft"),
        Units::Metric => format!("{:.0} m", domain::ft_to_m(altitude_ft)),
    }
}

/// Formats a distance in km per the Imperial/Metric units toggle -- distance
/// is stored/computed internally in km throughout this codebase, so Metric
/// uses it as-is and Imperial converts via `domain::km_to_mi`. `pub(super)`
/// (review patch, Story 6.2) so `ui/fids.rs` can reuse it too, rather than a
/// second duplicate of this same conversion -- same reasoning
/// `dimmed_ink_color`'s own visibility widening already established.
pub(super) fn format_distance(distance_km: f64, units: Units) -> String {
    match units {
        Units::Imperial => format!("{:.1} mi", domain::km_to_mi(distance_km)),
        Units::Metric => format!("{distance_km:.1} km"),
    }
}

/// Airline text shared by both identity-line functions below (Story 7.3) --
/// sourced from the resolved `Route`'s own `airline_name`, not
/// `aircraft.airline` (a different, always-`None` field, Story 1.3's scope
/// boundary). Review patch: filters an empty string the same way
/// `resolved_aircraft_type` already does, rather than trusting every
/// `RouteLookup` implementation to never produce one.
fn resolved_airline(route: Option<&Route>) -> &str {
    route
        .and_then(|r| r.airline_name.as_deref())
        .filter(|s| !s.is_empty())
        .unwrap_or("—")
}

/// Identity line for `render_top_ranked_callout` (Story 7.3) -- extracted as
/// a pure function for the same "extract for testability" reason
/// `dimmed_ink_color`/`detail::resolved_registration` already established.
/// Includes the callsign as its first segment, unlike `row_identity_line`
/// below (this callout has no separate callsign label of its own the way
/// each row does).
fn top_ranked_identity_line(
    top_ranked: &RankedAircraft,
    route: Option<&Route>,
    metadata: Option<&AircraftMetadata>,
) -> String {
    let callsign = top_ranked.aircraft.callsign.as_deref().unwrap_or("—");
    let airline = resolved_airline(route);
    let aircraft_type = resolved_aircraft_type(&top_ranked.aircraft, metadata);
    let route_text = resolved_route_text(route);
    format!("{callsign} · {airline} · {aircraft_type} · {route_text}")
}

/// Identity line for `render_row` (Story 7.3) -- no callsign segment, since
/// each row already renders its callsign as its own separate label above
/// this line.
fn row_identity_line(
    entry: &RankedAircraft,
    route: Option<&Route>,
    metadata: Option<&AircraftMetadata>,
) -> String {
    let airline = resolved_airline(route);
    let aircraft_type = resolved_aircraft_type(&entry.aircraft, metadata);
    let route_text = resolved_route_text(route);
    format!("{airline} · {aircraft_type} · {route_text}")
}

/// Review patch: returns the Frame's own `egui::Response` (its `.rect` is
/// the actually-painted background rect) purely so this is testable --
/// without it, the "does the visible Frame actually stretch to full width"
/// question can't be answered by anything except eyeballing a screenshot,
/// which is exactly how the original placement of this story's fix shipped
/// as a silent no-op. Callers that don't need it (the real render loop)
/// simply don't bind the return value.
fn render_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    entry: &RankedAircraft,
    dimmed: bool,
    units: Units,
    route: Option<&Route>,
    metadata: Option<&AircraftMetadata>,
) -> egui::Response {
    let callsign_color = dimmed_ink_color(dimmed, palette);
    egui::Frame::new()
        .fill(palette.surface_raised)
        .corner_radius(theme::rounding::SM)
        .inner_margin(egui::Margin::symmetric(
            theme::spacing::S4 as i8,
            theme::spacing::S3 as i8,
        ))
        .show(ui, |ui| {
            // Review patch: the caller (`render`) already gives this
            // function's *outer* `ui` a full-width `max_rect` (`row_rect`,
            // derived fresh each frame from `ui.available_width()`) for the
            // row's click-interaction region -- but `egui::Frame::begin`
            // creates a genuinely separate `content_ui` via
            // `ui.new_child(...)` with its own fresh `Placer`, and the
            // Frame's painted background rect comes from
            // `content_ui.min_rect()`, not anything set on the outer `ui`
            // (confirmed against the real egui 0.34.3 source: `Frame::begin`
            // in `containers/frame.rs`). The original placement of this
            // `set_min_width` call (on the outer `ui`, before
            // `Frame::new()`) was therefore a no-op for the Frame's visible
            // width -- calling it here, on the `ui` this closure actually
            // receives (`content_ui`), is what's required for the Frame to
            // stretch to the already-available width instead of shrinking
            // to content.
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(entry.aircraft.callsign.as_deref().unwrap_or("—"))
                            .font(theme::font_id_data())
                            .color(callsign_color),
                    );

                    let identity_line = row_identity_line(entry, route, metadata);
                    ui.label(
                        egui::RichText::new(identity_line)
                            .font(theme::font_id_ui())
                            .color(palette.ink_secondary),
                    );
                });

                ui.add_space(theme::spacing::S4);

                let altitude_text = entry
                    .aircraft
                    .altitude_ft
                    .map(|ft| format_altitude(ft, units))
                    .unwrap_or_else(|| "—".to_string());
                ui.label(
                    egui::RichText::new(altitude_text)
                        .font(theme::font_id_ui())
                        .color(palette.ink_secondary),
                );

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

                if let Some(prediction) = &entry.prediction {
                    ui.add_space(theme::spacing::S4);
                    confidence_badge::render(ui, palette, prediction.confidence);
                }
            });
        })
        .response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::NormalizedAircraft;

    fn sample_aircraft(icao_hex: &str, latitude: f64, longitude: f64) -> NormalizedAircraft {
        NormalizedAircraft {
            icao_hex: icao_hex.to_string(),
            callsign: None,
            registration: None,
            aircraft_type: None,
            manufacturer: None,
            operator: None,
            origin: None,
            destination: None,
            airline: None,
            latitude,
            longitude,
            altitude_ft: Some(10_000.0),
            ground_speed_kt: None,
            vertical_speed_fpm: None,
            heading_deg: None,
            squawk: None,
            category: None,
            data_timestamp: chrono::Utc::now(),
        }
    }

    /// Wraps a `NormalizedAircraft` as an unpredicted snapshot entry --
    /// what `ranked_aircraft` now takes instead of a bare `NormalizedAircraft`
    /// slice (Story 3.1). Most tests don't care about prediction, hence this
    /// always-`None` convenience; `entry_with_prediction` below is for the
    /// tests that do.
    fn entry(aircraft: NormalizedAircraft) -> AircraftWithPrediction {
        AircraftWithPrediction {
            aircraft,
            prediction: None,
        }
    }

    fn entry_with_prediction(
        aircraft: NormalizedAircraft,
        prediction: domain::Prediction,
    ) -> AircraftWithPrediction {
        AircraftWithPrediction {
            aircraft,
            prediction: Some(prediction),
        }
    }

    fn sample_ranked(aircraft: NormalizedAircraft) -> RankedAircraft {
        RankedAircraft {
            aircraft,
            distance_km: 5.5,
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
            airline_iata: Some("UA".to_string()),
            airline_icao: Some("UAL".to_string()),
        }
    }

    fn sample_metadata() -> AircraftMetadata {
        AircraftMetadata {
            registration: "N12345".to_string(),
            type_description: Some("A330 202".to_string()),
            icao_type: Some("A332".to_string()),
            manufacturer: Some("Airbus".to_string()),
            registered_owner: Some("Sample Airlines".to_string()),
            photo_url: None,
        }
    }

    #[test]
    fn top_ranked_identity_line_shows_resolved_airline_type_and_route_when_present() {
        let ranked = sample_ranked(NormalizedAircraft {
            callsign: Some("UAL123".to_string()),
            aircraft_type: Some("B738".to_string()),
            ..sample_aircraft("abc123", 0.05, 0.0)
        });
        let route = sample_route();
        let metadata = sample_metadata();
        assert_eq!(
            top_ranked_identity_line(&ranked, Some(&route), Some(&metadata)),
            "UAL123 · United Airlines · B738 · PANC → KORD"
        );
    }

    #[test]
    fn top_ranked_identity_line_shows_dashes_when_nothing_resolved() {
        let ranked = sample_ranked(sample_aircraft("abc123", 0.05, 0.0));
        assert_eq!(
            top_ranked_identity_line(&ranked, None, None),
            "— · — · — · —"
        );
    }

    #[test]
    fn row_identity_line_shows_resolved_airline_and_route_when_present() {
        let ranked = sample_ranked(NormalizedAircraft {
            aircraft_type: Some("B738".to_string()),
            ..sample_aircraft("abc123", 0.05, 0.0)
        });
        let route = sample_route();
        assert_eq!(
            row_identity_line(&ranked, Some(&route), None),
            "United Airlines · B738 · PANC → KORD"
        );
    }

    #[test]
    fn row_identity_line_shows_a_dash_for_airline_when_the_resolved_route_has_no_airline() {
        // A real, reachable partial-resolution combination: adsbdb resolves
        // a route without a registered airline on record (Story 6.1 AC #2's
        // own precedent -- a route can be found with no airline at all).
        let ranked = sample_ranked(NormalizedAircraft {
            aircraft_type: Some("B738".to_string()),
            ..sample_aircraft("abc123", 0.05, 0.0)
        });
        let route = Route {
            airline_name: None,
            ..sample_route()
        };
        assert_eq!(
            row_identity_line(&ranked, Some(&route), None),
            "— · B738 · PANC → KORD"
        );
    }

    #[test]
    fn row_identity_line_falls_back_to_metadata_icao_type_when_live_feed_type_is_missing() {
        // OpenSky never supplies `aircraft_type` -- the row must fall back
        // to the resolved metadata's ICAO type designator (AC #2), the same
        // fallback-not-override precedent Story 7.2 established for the
        // Detail pane.
        let ranked = sample_ranked(sample_aircraft("abc123", 0.05, 0.0)); // aircraft_type: None
        let metadata = sample_metadata();
        assert_eq!(
            row_identity_line(&ranked, None, Some(&metadata)),
            "— · A332 · —"
        );
    }

    #[test]
    fn row_identity_line_shows_dashes_when_nothing_resolved() {
        // AC #3: an aircraft further down the list with no resolved data
        // keeps showing "—" for every unresolved portion, exactly as today.
        let ranked = sample_ranked(sample_aircraft("abc123", 0.05, 0.0));
        assert_eq!(row_identity_line(&ranked, None, None), "— · — · —");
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
    fn the_one_prefers_the_selected_aircraft_when_present() {
        let snapshot = vec![
            entry(NormalizedAircraft {
                altitude_ft: Some(30_000.0), // high -> top-ranked
                ..sample_aircraft("top", 0.05, 0.0)
            }),
            entry(NormalizedAircraft {
                altitude_ft: Some(900.0), // low -> not top-ranked
                ..sample_aircraft("other", 0.05, 0.0)
            }),
        ];
        let ranked = app::ranked_aircraft(&snapshot, 0.0, 0.0, 50.0);
        assert_eq!(the_one_icao_hex(&ranked, Some("other")), "other");
    }

    #[test]
    fn the_one_falls_back_to_top_ranked_when_nothing_selected() {
        let snapshot = vec![
            entry(NormalizedAircraft {
                altitude_ft: Some(30_000.0),
                ..sample_aircraft("top", 0.05, 0.0)
            }),
            entry(NormalizedAircraft {
                altitude_ft: Some(900.0),
                ..sample_aircraft("other", 0.05, 0.0)
            }),
        ];
        let ranked = app::ranked_aircraft(&snapshot, 0.0, 0.0, 50.0);
        assert_eq!(the_one_icao_hex(&ranked, None), "top");
    }

    #[test]
    fn the_one_falls_back_to_top_ranked_when_selected_aircraft_is_gone() {
        let snapshot = vec![entry(sample_aircraft("top", 0.05, 0.0))];
        let ranked = app::ranked_aircraft(&snapshot, 0.0, 0.0, 50.0);
        assert_eq!(the_one_icao_hex(&ranked, Some("vanished")), "top");
    }

    #[test]
    fn with_confidence_forced_to_low_downgrades_an_existing_prediction() {
        let snapshot = vec![entry_with_prediction(
            sample_aircraft("abc123", 0.05, 0.0),
            domain::Prediction {
                predicted_latitude: 0.05,
                predicted_longitude: 0.0,
                confidence: domain::PredictionConfidence::High,
            },
        )];
        let ranked = app::ranked_aircraft(&snapshot, 0.0, 0.0, 50.0);
        let original = ranked[0].clone();

        let downgraded = with_confidence_forced_to_low(ranked.into_iter().next().unwrap());

        assert_eq!(
            downgraded.prediction.as_ref().map(|p| p.confidence),
            Some(domain::PredictionConfidence::Low)
        );
        // Everything else is untouched -- "last-known data" is frozen, not
        // re-projected.
        assert_eq!(downgraded.aircraft.icao_hex, original.aircraft.icao_hex);
        assert_eq!(downgraded.distance_km, original.distance_km);
        assert_eq!(downgraded.bearing_deg, original.bearing_deg);
        assert_eq!(
            downgraded.prediction.as_ref().map(|p| p.predicted_latitude),
            original.prediction.as_ref().map(|p| p.predicted_latitude)
        );
    }

    #[test]
    fn with_confidence_forced_to_low_is_a_no_op_without_a_prediction() {
        let snapshot = vec![entry(sample_aircraft("abc123", 0.05, 0.0))];
        let ranked = app::ranked_aircraft(&snapshot, 0.0, 0.0, 50.0);

        let result = with_confidence_forced_to_low(ranked.into_iter().next().unwrap());

        assert!(result.prediction.is_none());
    }

    /// Review patch: real regression test for the "the visible Frame no-op'd
    /// instead of stretching to full width" bug the review caught. Puts
    /// `render_row` inside a `ui.scope_builder(...max_rect(...))` scope of a
    /// *known* width, mirroring exactly how the real `render()` call site
    /// scopes each row via its own `row_rect`, then asserts the returned
    /// `Response`'s `.rect` (the Frame's actually-painted background rect)
    /// matches that width -- not just "renders without panicking," which
    /// the original (broken) placement of the fix would have passed too.
    #[test]
    fn render_row_frame_stretches_to_the_full_width_of_its_scope() {
        let palette = theme::Palette::for_theme(true);
        let ranked = sample_ranked(sample_aircraft("abc123", 0.05, 0.0));
        let scope_width = 400.0;
        let scope_rect =
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(scope_width, 56.0));

        let mut captured_width = None;
        egui::__run_test_ui(|ui| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(scope_rect), |ui| {
                let response =
                    render_row(ui, &palette, &ranked, false, Units::Imperial, None, None);
                captured_width = Some(response.rect.width());
            });
        });

        let width = captured_width.expect("render_row should have run and returned a response");
        assert!(
            (width - scope_width).abs() < 1.0,
            "the row's visible Frame should stretch to the full width of its scope \
             ({scope_width}), but was {width}"
        );
    }

    #[test]
    fn render_does_not_panic_for_any_state() {
        use crate::app::Location;

        let resolved = ObserverLocationState::Resolved(Location {
            latitude: 0.0,
            longitude: 0.0,
            altitude_m: None,
        });
        // One entry with a prediction (exercises the new Confidence badge
        // render path, both the per-row badge and the top-ranked callout's
        // badge, since this is the only/top entry) and one without (keeps
        // the no-badge branch covered by this same smoke test too).
        let predicted_snapshot = vec![entry_with_prediction(
            sample_aircraft("abc123", 0.05, 0.0),
            domain::Prediction {
                predicted_latitude: 0.05,
                predicted_longitude: 0.0,
                confidence: domain::PredictionConfidence::High,
            },
        )];
        let unpredicted_snapshot = vec![entry(sample_aircraft("abc123", 0.05, 0.0))];

        let cases: [(Vec<AircraftWithPrediction>, ObserverLocationState); 5] = [
            (Vec::new(), ObserverLocationState::Pending),
            (Vec::new(), ObserverLocationState::Failed),
            (Vec::new(), resolved.clone()),           // Empty state
            (unpredicted_snapshot, resolved.clone()), // Populated state, no badge
            (predicted_snapshot, resolved),           // Populated state, with badge
        ];

        for dark_mode in [true, false] {
            for (snapshot, state) in cases.clone() {
                egui::__run_test_ui(|ui| {
                    let ctx = ui.ctx().clone();
                    render(
                        ui,
                        &ctx,
                        dark_mode,
                        &snapshot,
                        &state,
                        50.0,
                        None,
                        false,
                        Units::Imperial,
                        &HashMap::new(),
                        &HashMap::new(),
                    );
                });
            }
        }
    }

    #[test]
    fn render_does_not_panic_when_dimmed() {
        use crate::app::Location;

        let resolved = ObserverLocationState::Resolved(Location {
            latitude: 0.0,
            longitude: 0.0,
            altitude_m: None,
        });
        let snapshot = vec![entry(sample_aircraft("abc123", 0.05, 0.0))];

        egui::__run_test_ui(|ui| {
            let ctx = ui.ctx().clone();
            render(
                ui,
                &ctx,
                true,
                &snapshot,
                &resolved,
                50.0,
                None,
                true,
                Units::Imperial,
                &HashMap::new(),
                &HashMap::new(),
            );
        });
    }

    /// Runs `render` across three synthetic frames on the same `Context` --
    /// hover in frame 1, press in frame 2, release in frame 3 -- mirroring
    /// how a real mouse click arrives across separate input polls. egui's
    /// hover state for a widget is only available starting the frame *after*
    /// that widget was first registered (hit-testing needs that frame's full
    /// layout, which isn't known until it finishes), so a press delivered on
    /// the very first frame a row exists is not yet seen as "on" that row --
    /// confirmed empirically: collapsing this to two frames (press+release)
    /// leaves `is_pointer_button_down_on()` false throughout.
    fn simulate_click(
        ctx: &egui::Context,
        pos: egui::Pos2,
        snapshot: &[AircraftWithPrediction],
        observer_location: &ObserverLocationState,
    ) -> Option<String> {
        let hover = egui::RawInput {
            events: vec![egui::Event::PointerMoved(pos)],
            ..Default::default()
        };
        let _ = ctx.run_ui(hover, |ui| {
            let ctx = ui.ctx().clone();
            render(
                ui,
                &ctx,
                true,
                snapshot,
                observer_location,
                50.0,
                None,
                false,
                Units::Imperial,
                &HashMap::new(),
                &HashMap::new(),
            );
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
            let ctx = ui.ctx().clone();
            render(
                ui,
                &ctx,
                true,
                snapshot,
                observer_location,
                50.0,
                None,
                false,
                Units::Imperial,
                &HashMap::new(),
                &HashMap::new(),
            );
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
        let mut clicked_hex: Option<String> = None;
        let _ = ctx.run_ui(release, |ui| {
            let ctx = ui.ctx().clone();
            clicked_hex = render(
                ui,
                &ctx,
                true,
                snapshot,
                observer_location,
                50.0,
                None,
                false,
                Units::Imperial,
                &HashMap::new(),
                &HashMap::new(),
            );
        });
        clicked_hex
    }

    /// The top-ranked Direction Assistance callout (Story 2.1) now renders
    /// above the row list, so row 0's rect no longer starts at the root
    /// `Ui`'s origin. Empirically measured (with the same
    /// `FontDefinitions::empty()` test setup `simulate_click` itself uses,
    /// so it's self-consistent) rather than derived from font metrics that
    /// aren't available without loaded fonts -- same "measure it, don't
    /// guess it" discipline as `ROW_HEIGHT` itself.
    const CALLOUT_HEIGHT_FOR_TESTS: f32 = 88.0;

    #[test]
    fn clicking_a_row_returns_its_icao_hex() {
        use crate::app::Location;

        let resolved = ObserverLocationState::Resolved(Location {
            latitude: 0.0,
            longitude: 0.0,
            altitude_m: None,
        });
        let snapshot = vec![entry(sample_aircraft("abc123", 0.05, 0.0))];

        // `animate_value_with_time` returns its target value immediately on
        // a widget's first-ever frame (no prior state to animate from) --
        // so row 0's rect is deterministic here, unlike in the real app
        // where re-sorts animate between frames.
        let click_pos = egui::pos2(10.0, CALLOUT_HEIGHT_FOR_TESTS + ROW_HEIGHT / 2.0);

        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::empty());

        let clicked_hex = simulate_click(&ctx, click_pos, &snapshot, &resolved);
        assert_eq!(clicked_hex.as_deref(), Some("abc123"));
    }

    #[test]
    fn clicking_empty_space_below_the_rows_returns_none() {
        use crate::app::Location;

        let resolved = ObserverLocationState::Resolved(Location {
            latitude: 0.0,
            longitude: 0.0,
            altitude_m: None,
        });
        let snapshot = vec![entry(sample_aircraft("abc123", 0.05, 0.0))];

        // Well below the single row's ROW_HEIGHT-tall rect.
        let click_pos = egui::pos2(10.0, CALLOUT_HEIGHT_FOR_TESTS + ROW_HEIGHT * 5.0);

        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::empty());

        let clicked_hex = simulate_click(&ctx, click_pos, &snapshot, &resolved);
        assert_eq!(clicked_hex, None);
    }
}
