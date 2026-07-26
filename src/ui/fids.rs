//! FIDS Rotating Single-Aircraft Board (Epic 6/7, Stories 6.2/7.4) --
//! a departures-board-style view that rotates through the top 5 nearby
//! aircraft by Visibility Score, one at a time, each with its resolved
//! route (Story 6.1) and metadata (Story 7.1) where available.
//!
//! Display-only: unlike Main List/Compass View, the FIDS board has no
//! click/selection handling and no row-position resort animation -- no AC
//! for these stories asks for either, and this is a deliberate, disclosed
//! scope boundary, not an oversight.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::app::{
    self, AircraftMetadata, AircraftWithPrediction, ObserverLocationState, RankedAircraft, Route,
};
use crate::config::Units;
use crate::domain;

use super::detail::{resolved_aircraft_type, resolved_manufacturer, resolved_route_text};
use super::main_list;
use super::theme;

/// How long each rotating board entry stays displayed before advancing to
/// the next (Story 7.4, AC #2) -- no formula specified for the exact
/// number, the same "first-pass judgment call within a stated framing"
/// honesty this codebase already applies to `ROUTE_CACHE_TTL_SECONDS`/
/// `domain::visibility_score`.
pub(super) const FIDS_ROTATION_INTERVAL: Duration = Duration::from_secs(6);

/// Computes which entry should be displayed this frame, and whether the
/// rotation clock resets (Story 7.4, AC #2/#3/#4) -- pure, so the timing/
/// clamping/wraparound logic has a direct unit test independent of egui,
/// the same "extract for testability" precedent this codebase applies
/// everywhere else.
///
/// `len == 0` resets to index 0 and resets `last_rotation` to `now`, so a
/// later non-empty cycle starts a fresh full interval rather than
/// inheriting a stale elapsed duration accrued during the empty gap.
/// Otherwise `current_index` is clamped into `0..len` (AC #3) before
/// deciding whether to advance. For `len == 1` this computes
/// `(0 + 1) % 1 == 0` every time it "advances" -- a correct no-op
/// display-wise (AC #4) even though `last_rotation` still resets each
/// interval internally; that's harmless.
pub(super) fn rotation_index_for_frame(
    current_index: usize,
    last_rotation: Instant,
    now: Instant,
    len: usize,
) -> (usize, Instant) {
    if len == 0 {
        return (0, now);
    }
    let clamped = current_index.min(len - 1);
    if now.duration_since(last_rotation) >= FIDS_ROTATION_INTERVAL {
        ((clamped + 1) % len, now)
    } else {
        (clamped, last_rotation)
    }
}

/// Pairs each of the top `app::FIDS_TOP_N` ranked aircraft with its
/// resolved route, if any is currently published (Story 6.2, AC #2).
/// Extracted as its own pure function (same "extract for testability"
/// precedent `main_list.rs`'s `dimmed_ink_color` already established) so the
/// join logic has a direct unit test independent of egui.
pub(super) fn fids_rows<'a>(
    ranked: &'a [RankedAircraft],
    top_routes: &'a HashMap<String, Route>,
    resolved_metadata: &'a HashMap<String, AircraftMetadata>,
) -> Vec<(
    &'a RankedAircraft,
    Option<&'a Route>,
    Option<&'a AircraftMetadata>,
)> {
    ranked
        .iter()
        .take(app::FIDS_TOP_N)
        .map(|entry| {
            (
                entry,
                top_routes.get(&entry.aircraft.icao_hex),
                resolved_metadata.get(&entry.aircraft.icao_hex),
            )
        })
        .collect()
}

/// Renders the FIDS body inside `ui`. Same `Pending`/`Failed`/empty-state
/// handling as `main_list::render`/`compass::render`, reusing their state
/// renderers directly rather than duplicating them.
#[allow(clippy::too_many_arguments)] // each parameter is independently justified above (including `resolved_metadata`/`resolved_logos`/`ctx`/`rotation_index`/`last_rotation`, Stories 7.4/8.1); a params-struct wrapper isn't warranted by this story's scope (same precedent as app::start_polling / main_list::render)
pub fn render(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    dark_mode: bool,
    aircraft_snapshot: &[AircraftWithPrediction],
    observer_location: &ObserverLocationState,
    detection_radius_km: f64,
    top_routes: &HashMap<String, Route>,
    resolved_metadata: &HashMap<String, AircraftMetadata>,
    resolved_logos: &HashMap<String, Vec<u8>>,
    dimmed: bool,
    units: Units,
    rotation_index: &mut usize,
    last_rotation: &mut Instant,
) {
    let palette = theme::Palette::for_theme(dark_mode);

    let observer = match observer_location {
        ObserverLocationState::Pending => {
            main_list::render_loading_state(ui, &palette);
            // Review patch: mirrors the `ranked.is_empty()` reset below --
            // without it, a stale `last_rotation` accrued while the
            // location was still resolving (or while the FIDS tab wasn't
            // even the active view, since this function only runs while it
            // is) makes the very first populated render immediately skip
            // past the entry the user should see first.
            *rotation_index = 0;
            *last_rotation = Instant::now();
            ctx.request_repaint_after(FIDS_ROTATION_INTERVAL);
            return;
        }
        ObserverLocationState::Failed => {
            main_list::render_location_unavailable_state(ui, &palette);
            *rotation_index = 0;
            *last_rotation = Instant::now();
            ctx.request_repaint_after(FIDS_ROTATION_INTERVAL);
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
        // Resets the rotation clock so a later non-empty cycle starts a
        // fresh full interval, not one inherited from before this gap.
        *rotation_index = 0;
        *last_rotation = Instant::now();
        ctx.request_repaint_after(FIDS_ROTATION_INTERVAL);
        return;
    }

    let rows = fids_rows(&ranked, top_routes, resolved_metadata);
    let now = Instant::now();
    let (index, new_last_rotation) =
        rotation_index_for_frame(*rotation_index, *last_rotation, now, rows.len());
    *rotation_index = index;
    *last_rotation = new_last_rotation;

    let (entry, route, metadata) = rows[*rotation_index];
    render_board_entry(
        ui,
        &palette,
        entry,
        route,
        metadata,
        resolved_logos,
        dimmed,
        units,
    );

    // AC #5: keeps the display advancing on its own while the FIDS tab is
    // active, without requiring user input to trigger a redraw -- scoped to
    // only this function, which is only ever called while `View::Fids` is
    // active (see `ui/mod.rs`). `FlightScopeApp::ui()` already runs a
    // separate, coarser `STATE_POLL_INTERVAL` (1s) repaint tick every frame
    // regardless of view; this call only requests an occasionally-earlier
    // wakeup near the 6-second rotation boundary, it does not introduce
    // continuous repainting where none existed before.
    ctx.request_repaint_after(
        FIDS_ROTATION_INTERVAL.saturating_sub(now.duration_since(*last_rotation)),
    );
}

/// Renders the single currently-rotated-to entry as a departures-board-style
/// panel (Stories 7.4/8.1) -- no DESIGN.md token exists for this exact
/// composition, the same "no spec exists, this story originates it"
/// situation `ui/detail.rs`'s own panel composition already documents.
/// Deliberately more prominent than Story 6.2's original cramped row (larger
/// callsign, more breathing room, the airline's own logo where resolved)
/// since it's now the only thing on screen, not one of five -- Story 8.1
/// expands this further to fill more of the FIDS tab's available panel
/// space (AC #3).
#[allow(clippy::too_many_arguments)] // each parameter is independently justified above (including `resolved_logos`, Story 8.1); a params-struct wrapper isn't warranted by this story's scope (same precedent as `render`/`app::start_polling`/`main_list::render`)
fn render_board_entry(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    entry: &RankedAircraft,
    route: Option<&Route>,
    metadata: Option<&AircraftMetadata>,
    resolved_logos: &HashMap<String, Vec<u8>>,
    dimmed: bool,
    units: Units,
) {
    let callsign_color = main_list::dimmed_ink_color(dimmed, palette);
    // Story 8.1: the logo is keyed by the resolved route's airline IATA
    // code, not `icao_hex` (see `app/mod.rs`'s `resolved_logos` doc comment)
    // -- `None` here (no route, no airline code, or the code isn't cached
    // yet) means text-only rendering below, unchanged from Story 7.4.
    let airline_iata = route.and_then(|route| route.airline_iata.as_deref());
    let logo_bytes = airline_iata.and_then(|iata| resolved_logos.get(iata));

    // AC #3: claim the full available panel space (not just whatever the
    // frame's own content would naturally size to) before drawing the frame
    // inside it, so the board reads as filling the FIDS tab rather than a
    // small card floating in empty space.
    ui.set_min_size(ui.available_size());
    egui::Frame::new()
        .fill(palette.surface_raised)
        .corner_radius(theme::rounding::LG)
        .inner_margin(egui::Margin::symmetric(
            theme::spacing::S8 as i8,
            theme::spacing::S6 as i8,
        ))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // Story 8.1, AC #2: the logo, when resolved -- no drop
                // shadow or gradient frame around it (DESIGN.md: "flat
                // surfaces + glow only"), just a matching corner radius.
                // Missing entirely (most common case today, since this
                // relies on a free best-effort source) is never a blocking
                // or broken state -- the text fields to the right render
                // identically either way.
                if let (Some(iata), Some(bytes)) = (airline_iata, logo_bytes) {
                    ui.add(
                        egui::Image::from_bytes(
                            format!("bytes://airline-logo/{iata}"),
                            bytes.clone(),
                        )
                        .max_size(egui::vec2(96.0, 96.0))
                        .corner_radius(theme::rounding::MD),
                    );
                    ui.add_space(theme::spacing::S6);
                }

                ui.vertical(|ui| {
                    // Callsign, big -- matches the Aircraft Detail panel's own
                    // "big callsign" treatment, more prominent than Story 6.2's
                    // original row-sized `font_id_data()`.
                    ui.label(
                        egui::RichText::new(entry.aircraft.callsign.as_deref().unwrap_or("—"))
                            .font(theme::font_id_data_lg())
                            .color(callsign_color),
                    );
                    ui.add_space(theme::spacing::S2);

                    // Hardware: type + manufacturer where resolved (AC #1) --
                    // reuses `detail::resolved_aircraft_type`/`resolved_manufacturer`
                    // rather than reimplementing their fallback logic a third time.
                    let aircraft_type = resolved_aircraft_type(&entry.aircraft, metadata);
                    let manufacturer = resolved_manufacturer(&entry.aircraft, metadata);
                    ui.label(
                        egui::RichText::new(format!("{aircraft_type} · {manufacturer}"))
                            .font(theme::font_id_ui())
                            .color(palette.ink_secondary),
                    );
                    ui.add_space(theme::spacing::S3);

                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(main_list::format_distance(
                                entry.distance_km,
                                units,
                            ))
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
                    });
                    ui.add_space(theme::spacing::S3);

                    // The route is this view's headline datum (the whole reason
                    // Epic 6 exists) -- rendered in `accent_amber`, DESIGN.md's
                    // "eye should land here first" signal color, same treatment
                    // reserved elsewhere for primary/top-ranked content. Persists
                    // through `dimmed` (unlike `ink_primary`/`ink_secondary`),
                    // matching `confidence_badge.rs`'s own established precedent
                    // that accent colors are untouched by dimming. Reuses
                    // `detail::resolved_route_text` rather than a third
                    // duplicate `domain::format_route` call site.
                    let route_text = resolved_route_text(route);
                    ui.label(
                        egui::RichText::new(route_text)
                            .font(theme::font_id_data())
                            .color(palette.accent_amber),
                    );
                });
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
    fn fids_rows_pairs_each_entry_with_its_resolved_route_and_metadata_when_present() {
        let ranked = vec![sample_ranked("abc123")];
        let mut top_routes = HashMap::new();
        top_routes.insert("abc123".to_string(), sample_route());
        let mut resolved_metadata = HashMap::new();
        resolved_metadata.insert("abc123".to_string(), sample_metadata());

        let rows = fids_rows(&ranked, &top_routes, &resolved_metadata);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1, Some(&sample_route()));
        assert_eq!(rows[0].2, Some(&sample_metadata()));
    }

    #[test]
    fn fids_rows_pairs_an_unresolved_entry_with_none() {
        let ranked = vec![sample_ranked("abc123")];
        let top_routes = HashMap::new();
        let resolved_metadata = HashMap::new();

        let rows = fids_rows(&ranked, &top_routes, &resolved_metadata);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1, None);
        assert_eq!(rows[0].2, None);
    }

    #[test]
    fn fids_rows_takes_at_most_fids_top_n_even_with_more_ranked_aircraft() {
        let ranked: Vec<RankedAircraft> = (0..(app::FIDS_TOP_N + 2))
            .map(|i| sample_ranked(&format!("ac{i}")))
            .collect();
        let top_routes = HashMap::new();
        let resolved_metadata = HashMap::new();

        let rows = fids_rows(&ranked, &top_routes, &resolved_metadata);
        assert_eq!(rows.len(), app::FIDS_TOP_N);
    }

    #[test]
    fn fids_rows_with_fewer_than_fids_top_n_returns_all_of_them() {
        let ranked = vec![sample_ranked("abc123"), sample_ranked("def456")];
        let top_routes = HashMap::new();
        let resolved_metadata = HashMap::new();

        let rows = fids_rows(&ranked, &top_routes, &resolved_metadata);
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn rotation_index_for_frame_advances_once_the_interval_has_elapsed() {
        let last_rotation = Instant::now() - FIDS_ROTATION_INTERVAL;
        let now = Instant::now();
        let (index, new_last) = rotation_index_for_frame(0, last_rotation, now, 3);
        assert_eq!(index, 1);
        assert_eq!(new_last, now);
    }

    #[test]
    fn rotation_index_for_frame_wraps_back_to_the_first_after_the_last() {
        let last_rotation = Instant::now() - FIDS_ROTATION_INTERVAL;
        let now = Instant::now();
        let (index, _) = rotation_index_for_frame(2, last_rotation, now, 3);
        assert_eq!(index, 0);
    }

    #[test]
    fn rotation_index_for_frame_stays_put_before_the_interval_elapses() {
        let last_rotation = Instant::now();
        let now = last_rotation;
        let (index, new_last) = rotation_index_for_frame(1, last_rotation, now, 3);
        assert_eq!(index, 1);
        assert_eq!(new_last, last_rotation);
    }

    #[test]
    fn rotation_index_for_frame_clamps_an_out_of_range_index_down() {
        // The list shrank (e.g. from 5 to 2 entries) since the last frame --
        // an index of 4 is no longer valid.
        let last_rotation = Instant::now();
        let now = last_rotation;
        let (index, _) = rotation_index_for_frame(4, last_rotation, now, 2);
        assert_eq!(index, 1);
    }

    #[test]
    fn rotation_index_for_frame_resets_to_zero_and_resets_the_clock_when_empty() {
        let last_rotation = Instant::now() - FIDS_ROTATION_INTERVAL * 10;
        let now = Instant::now();
        let (index, new_last) = rotation_index_for_frame(3, last_rotation, now, 0);
        assert_eq!(index, 0);
        assert_eq!(new_last, now);
    }

    #[test]
    fn rotation_index_for_frame_is_a_no_op_with_exactly_one_entry() {
        let last_rotation = Instant::now() - FIDS_ROTATION_INTERVAL;
        let now = Instant::now();
        let (index, _) = rotation_index_for_frame(0, last_rotation, now, 1);
        assert_eq!(index, 0);
    }

    /// Review patch: unlike the tests above (which call `rotation_index_for_frame`
    /// directly), this exercises the actual wiring inside `render()` itself --
    /// that it reads `*rotation_index`/`*last_rotation`, computes `rows.len()`
    /// from the real resolved snapshot, calls the pure function, and writes
    /// both results back correctly -- across real, successive `render()` calls,
    /// not just the standalone pure function in isolation.
    #[test]
    fn render_advances_and_wraps_rotation_state_across_successive_calls() {
        use crate::app::Location;

        let resolved = ObserverLocationState::Resolved(Location {
            latitude: 0.0,
            longitude: 0.0,
            altitude_m: None,
        });
        let aircraft_a = NormalizedAircraft {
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
        let mut aircraft_b = aircraft_a.clone();
        aircraft_b.icao_hex = "def456".to_string();
        let snapshot = vec![
            AircraftWithPrediction {
                aircraft: aircraft_a,
                prediction: None,
            },
            AircraftWithPrediction {
                aircraft: aircraft_b,
                prediction: None,
            },
        ];
        let top_routes = HashMap::new();
        let resolved_metadata = HashMap::new();
        let resolved_logos = HashMap::new();

        let mut rotation_index = 0usize;
        // Seeded in the past so the very first `render()` call below advances
        // immediately, exactly as a real render would after the interval
        // elapses.
        let mut last_rotation = Instant::now() - FIDS_ROTATION_INTERVAL;
        let ctx = egui::Context::default();

        egui::__run_test_ui(|ui| {
            render(
                ui,
                &ctx,
                true,
                &snapshot,
                &resolved,
                50.0,
                &top_routes,
                &resolved_metadata,
                &resolved_logos,
                false,
                Units::Imperial,
                &mut rotation_index,
                &mut last_rotation,
            );
        });
        assert_eq!(rotation_index, 1, "first call should advance past index 0");

        egui::__run_test_ui(|ui| {
            render(
                ui,
                &ctx,
                true,
                &snapshot,
                &resolved,
                50.0,
                &top_routes,
                &resolved_metadata,
                &resolved_logos,
                false,
                Units::Imperial,
                &mut rotation_index,
                &mut last_rotation,
            );
        });
        assert_eq!(
            rotation_index, 1,
            "second call, made immediately after, should not have advanced yet"
        );

        // Force the interval to have elapsed again, then confirm the real
        // `render()` call wraps back to 0 (not just the pure function does).
        last_rotation -= FIDS_ROTATION_INTERVAL;
        egui::__run_test_ui(|ui| {
            render(
                ui,
                &ctx,
                true,
                &snapshot,
                &resolved,
                50.0,
                &top_routes,
                &resolved_metadata,
                &resolved_logos,
                false,
                Units::Imperial,
                &mut rotation_index,
                &mut last_rotation,
            );
        });
        assert_eq!(
            rotation_index, 0,
            "third call should wrap back to the first entry"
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
        let aircraft_a = NormalizedAircraft {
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
        let mut aircraft_b = aircraft_a.clone();
        aircraft_b.icao_hex = "def456".to_string();
        aircraft_b.callsign = Some("SWA456".to_string());

        let single_snapshot = vec![AircraftWithPrediction {
            aircraft: aircraft_a.clone(),
            prediction: None,
        }];
        let multi_snapshot = vec![
            AircraftWithPrediction {
                aircraft: aircraft_a,
                prediction: None,
            },
            AircraftWithPrediction {
                aircraft: aircraft_b,
                prediction: None,
            },
        ];
        let mut with_route = HashMap::new();
        with_route.insert("abc123".to_string(), sample_route());
        let without_route = HashMap::new();
        let mut with_metadata = HashMap::new();
        with_metadata.insert("abc123".to_string(), sample_metadata());
        let without_metadata = HashMap::new();
        let mut with_logo = HashMap::new();
        with_logo.insert("UA".to_string(), vec![0x89, 0x50, 0x4E, 0x47]);
        let without_logo = HashMap::new();

        // Review patch: named alias for clippy::type_complexity -- the raw
        // 5-tuple type was flagged as too complex to inline at the call site.
        type SmokeCase<'a> = (
            Vec<AircraftWithPrediction>,
            ObserverLocationState,
            &'a HashMap<String, Route>,
            &'a HashMap<String, AircraftMetadata>,
            &'a HashMap<String, Vec<u8>>,
            usize, // rotation_index to start from
        );
        let cases: [SmokeCase<'_>; 7] = [
            (
                Vec::new(),
                ObserverLocationState::Pending,
                &without_route,
                &without_metadata,
                &without_logo,
                0,
            ),
            (
                Vec::new(),
                ObserverLocationState::Failed,
                &without_route,
                &without_metadata,
                &without_logo,
                0,
            ),
            (
                Vec::new(),
                resolved.clone(),
                &without_route,
                &without_metadata,
                &without_logo,
                0,
            ), // Empty state
            (
                single_snapshot.clone(),
                resolved.clone(),
                &without_route,
                &without_metadata,
                &without_logo,
                0,
            ), // Populated, nothing resolved
            (
                single_snapshot.clone(),
                resolved.clone(),
                &with_route,
                &with_metadata,
                &without_logo,
                0,
            ), // Populated, route + metadata resolved, logo not yet cached
            (
                single_snapshot,
                resolved.clone(),
                &with_route,
                &with_metadata,
                &with_logo,
                0,
            ), // Populated, route + metadata + logo all resolved
            (
                multi_snapshot,
                resolved,
                &with_route,
                &with_metadata,
                &with_logo,
                1, // exercises a non-zero starting rotation_index
            ),
        ];

        for dark_mode in [true, false] {
            for dimmed in [true, false] {
                for (snapshot, state, top_routes, resolved_metadata, resolved_logos, start_index) in
                    &cases
                {
                    let mut rotation_index = *start_index;
                    let mut last_rotation = Instant::now();
                    egui::__run_test_ui(|ui| {
                        let ctx = ui.ctx().clone();
                        render(
                            ui,
                            &ctx,
                            dark_mode,
                            snapshot,
                            state,
                            50.0,
                            top_routes,
                            resolved_metadata,
                            resolved_logos,
                            dimmed,
                            Units::Imperial,
                            &mut rotation_index,
                            &mut last_rotation,
                        );
                    });
                }
            }
        }
    }
}
