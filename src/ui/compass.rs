//! Compass View (FR-13) -- nearby aircraft plotted around a compass rose
//! centered on the observer, a spatial alternative to Main List's numeric
//! ranking. Reuses `main_list::ranked_aircraft` and its Loading/Failed/Empty
//! state renderers directly rather than reimplementing them.
//!
//! **Explicit scope boundaries (not oversights):** a single hairline ring,
//! not the mockup's three range rings with distance labels and 30° tick
//! marks; no aircraft-roster sidebar. Epics.md's own AC text says "a
//! compass rose (hairline ring...)" -- singular -- and neither it nor
//! DESIGN.md's `components.compass-rose` token mention a roster; the
//! mockup's own embedded comment self-flags the roster as an unconfirmed
//! `ASSUMPTION`, not a spec requirement.

use eframe::egui;

use crate::app::{AircraftWithPrediction, ObserverLocationState};
use crate::config::Units;
use crate::domain;

use super::main_list;
use super::theme;

/// Rose radius as a fraction of the allocated square drawing region, leaving
/// room for cardinal labels drawn just outside the ring.
const ROSE_RADIUS_FRACTION: f32 = 0.4;
const CARDINAL_LABEL_MARGIN_PX: f32 = 14.0;
const OBSERVER_MARKER_RADIUS_PX: f32 = 3.0;
const MARKER_RADIUS_PX: f32 = 6.0;
const SELECTED_MARKER_RADIUS_PX: f32 = 7.0;
/// Floor on the allocated square region's side length -- without one, a
/// shrunk `CentralPanel` (e.g. Detail panel open on a near-minimum-width
/// window) can collapse the rose toward a single unreadable point. Chosen
/// so `rose_radius_px + CARDINAL_LABEL_MARGIN_PX` still fits within `side /
/// 2` at this floor, keeping the N/E/S/W cardinal labels from painting
/// outside the region too (the same underlying cause, one fix).
const MIN_ROSE_SIDE_PX: f32 = 200.0;

/// Renders the Compass View body inside `ui`. Same `Pending`/`Failed`/
/// `Resolved` state handling as `main_list::render`, reusing its state
/// renderers directly (`pub(super)` in `main_list.rs`) rather than
/// duplicating them.
///
/// Returns the `icao_hex` of a marker clicked *this frame* (Story 2.2's own
/// click-to-open-Detail trigger, Task 4), or `None` on every other frame.
#[allow(clippy::too_many_arguments)] // each parameter is independently justified above; a params-struct wrapper isn't warranted by this story's scope (same precedent as app::start_polling / main_list::render)
pub fn render(
    ui: &mut egui::Ui,
    dark_mode: bool,
    aircraft_snapshot: &[AircraftWithPrediction],
    observer_location: &ObserverLocationState,
    detection_radius_km: f64,
    selected_icao_hex: Option<&str>,
    dimmed: bool,
    units: Units,
) -> Option<String> {
    let palette = theme::Palette::for_theme(dark_mode);

    let observer = match observer_location {
        ObserverLocationState::Pending => {
            main_list::render_loading_state(ui, &palette);
            return None;
        }
        ObserverLocationState::Failed => {
            main_list::render_location_unavailable_state(ui, &palette);
            return None;
        }
        ObserverLocationState::Resolved(observer) => observer,
    };

    let ranked = main_list::ranked_aircraft(
        aircraft_snapshot,
        observer.latitude,
        observer.longitude,
        detection_radius_km,
    );

    let side = rose_side(ui.available_width(), ui.available_height());
    let (rose_rect, _response) =
        ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
    let center = rose_rect.center();
    let rose_radius_px = side * ROSE_RADIUS_FRACTION;

    render_rose_frame(ui, &palette, center, rose_radius_px);

    if ranked.is_empty() {
        main_list::render_empty_state(ui, &palette, detection_radius_km);
        return None;
    }

    let the_one_hex = main_list::the_one_icao_hex(&ranked, selected_icao_hex);
    let mut clicked_hex: Option<String> = None;

    for entry in &ranked {
        let offset = marker_offset(
            entry.bearing_deg,
            entry.distance_km,
            detection_radius_km,
            rose_radius_px,
        );
        let marker_pos = center + offset;
        let is_the_one = entry.aircraft.icao_hex == the_one_hex;
        let (color, marker_radius) = marker_style(is_the_one, dimmed, &palette);
        ui.painter().circle_filled(marker_pos, marker_radius, color);

        // Same click-sensing pattern `main_list.rs`'s row loop already
        // established: a manually-computed interact rect, not a built-in
        // clickable widget (there isn't one shaped like a plotted marker).
        let marker_diameter = marker_radius * 2.0;
        let marker_rect =
            egui::Rect::from_center_size(marker_pos, egui::vec2(marker_diameter, marker_diameter));
        let marker_response = ui.interact(
            marker_rect,
            egui::Id::new(("compass_marker_click", entry.aircraft.icao_hex.as_str())),
            egui::Sense::click(),
        );
        if marker_response.clicked() {
            clicked_hex = Some(entry.aircraft.icao_hex.clone());
        }
        if marker_response.hovered() {
            // AC #8: hover-only, not always-on, unlike the mockup's static
            // illustration (see this file's module doc comment).
            let label = format!(
                "{} · {}",
                entry.aircraft.callsign.as_deref().unwrap_or("—"),
                format_distance(entry.distance_km, units)
            );
            ui.painter().text(
                marker_pos + egui::vec2(marker_radius + 4.0, 0.0),
                egui::Align2::LEFT_CENTER,
                label,
                theme::font_id_data(),
                palette.ink_secondary,
            );
        }
    }

    clicked_hex
}

/// The allocated square drawing region's side length: the smaller of the
/// two available dimensions, floored at `MIN_ROSE_SIDE_PX` so a shrunk
/// `CentralPanel` can't collapse the rose toward a single point.
fn rose_side(available_width: f32, available_height: f32) -> f32 {
    available_width.min(available_height).max(MIN_ROSE_SIDE_PX)
}

/// Screen-space offset from the rose's center for an aircraft at the given
/// bearing/distance, scaled to the rose's radius -- a `ui/`-only rendering
/// concern (not `domain/`), the same category `main_list.rs`'s own
/// `ROW_HEIGHT`/animation-offset math already occupies. Standard
/// screen-space compass convention: 0deg/North is up (negative y, since
/// egui's y axis points down), 90deg/East is +x.
fn marker_offset(
    bearing_deg: f64,
    distance_km: f64,
    detection_radius_km: f64,
    rose_radius_px: f32,
) -> egui::Vec2 {
    let distance_fraction = (distance_km / detection_radius_km).clamp(0.0, 1.0) as f32;
    let angle_rad = bearing_deg.to_radians();
    rose_radius_px * distance_fraction * egui::vec2(angle_rad.sin() as f32, -angle_rad.cos() as f32)
}

/// Formats a distance in km per the Imperial/Metric units toggle (Epic 4,
/// FR22) -- same conversion/direction reasoning as `main_list.rs`'s
/// identical helper (distance is stored/computed internally in km, so
/// Imperial is the direction that needs converting).
fn format_distance(distance_km: f64, units: Units) -> String {
    match units {
        Units::Imperial => format!("{:.1} mi", domain::km_to_mi(distance_km)),
        Units::Metric => format!("{distance_km:.1} km"),
    }
}

/// Maps "is this the aircraft everything else agrees is 'the one'" to its
/// marker's (color, radius) -- extracted so a regression in this wiring has
/// a unit test to catch it, rather than only the pure `the_one_icao_hex`
/// resolver being covered.
///
/// `dimmed` (Story 3.5, AC #1) mutes the marker color via
/// `Color32::gamma_multiply` when `app/`'s `DataSourceStatus != Live` -- no
/// DESIGN.md token exists for a "dimmed marker" (only `{colors.ink-secondary}`
/// for dimmed *text*, which doesn't fit a marker fill), so this reuses the
/// existing amber/cyan colors via a mechanical brightness transform rather
/// than inventing a new hex value. 0.6 is a disclosed default -- no exact
/// factor is specified anywhere -- chosen to stay visibly muted while still
/// reading as the same hue.
fn marker_style(is_the_one: bool, dimmed: bool, palette: &theme::Palette) -> (egui::Color32, f32) {
    let (color, radius) = if is_the_one {
        (palette.accent_cyan, SELECTED_MARKER_RADIUS_PX)
    } else {
        (palette.accent_amber, MARKER_RADIUS_PX)
    };
    let color = if dimmed {
        color.gamma_multiply(0.6)
    } else {
        color
    };
    (color, radius)
}

/// Draws the ring, N/E/S/W cardinal labels, and the observer's own marker
/// at the center -- the parts of the rose that render regardless of whether
/// any aircraft are currently in range (AC #5's empty-rose requirement).
fn render_rose_frame(
    ui: &egui::Ui,
    palette: &theme::Palette,
    center: egui::Pos2,
    rose_radius_px: f32,
) {
    let painter = ui.painter();

    painter.circle_stroke(
        center,
        rose_radius_px,
        egui::Stroke::new(1.0_f32, palette.border_hairline),
    );
    painter.circle_filled(center, OBSERVER_MARKER_RADIUS_PX, palette.ink_primary);

    let label_offset = rose_radius_px + CARDINAL_LABEL_MARGIN_PX;
    let font = theme::font_id_data();
    for (dx, dy, label) in [
        (0.0, -label_offset, "N"),
        (label_offset, 0.0, "E"),
        (0.0, label_offset, "S"),
        (-label_offset, 0.0, "W"),
    ] {
        painter.text(
            center + egui::vec2(dx, dy),
            egui::Align2::CENTER_CENTER,
            label,
            font.clone(),
            palette.ink_primary,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Location;
    use crate::domain::NormalizedAircraft;
    use main_list::RankedAircraft;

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

    /// The underlying aircraft is always built at `(0.0, 0.0)` regardless of
    /// `bearing_deg`/`distance_km` -- fine for tests that only exercise
    /// `icao_hex`-keyed logic (nothing here uses the aircraft's raw lat/lon),
    /// but don't assume geographic consistency with the stated bearing/
    /// distance if reusing this helper for something that would care.
    fn sample_ranked(icao_hex: &str, bearing_deg: f64, distance_km: f64) -> RankedAircraft {
        RankedAircraft {
            aircraft: sample_aircraft(icao_hex, 0.0, 0.0),
            distance_km,
            bearing_deg,
            visibility_score: 0.5,
            prediction: None,
        }
    }

    /// Wraps a `NormalizedAircraft` as an unpredicted snapshot entry --
    /// what `render` now takes instead of a bare `NormalizedAircraft` slice
    /// (Story 3.1).
    fn entry(aircraft: NormalizedAircraft) -> AircraftWithPrediction {
        AircraftWithPrediction {
            aircraft,
            prediction: None,
        }
    }

    #[test]
    fn rose_side_uses_the_smaller_available_dimension() {
        assert_eq!(rose_side(500.0, 300.0), 300.0);
        assert_eq!(rose_side(300.0, 500.0), 300.0);
    }

    #[test]
    fn rose_side_floors_at_the_minimum_for_a_shrunk_panel() {
        assert_eq!(rose_side(50.0, 50.0), MIN_ROSE_SIDE_PX);
    }

    #[test]
    fn marker_style_the_one_is_cyan_and_larger() {
        let palette = theme::Palette::for_theme(true);
        let (color, radius) = marker_style(true, false, &palette);
        assert_eq!(color, palette.accent_cyan);
        assert_eq!(radius, SELECTED_MARKER_RADIUS_PX);
    }

    #[test]
    fn marker_style_ordinary_aircraft_is_amber_and_smaller() {
        let palette = theme::Palette::for_theme(true);
        let (color, radius) = marker_style(false, false, &palette);
        assert_eq!(color, palette.accent_amber);
        assert_eq!(radius, MARKER_RADIUS_PX);
    }

    #[test]
    fn marker_style_dimmed_the_one_is_a_muted_cyan_same_radius() {
        let palette = theme::Palette::for_theme(true);
        let (color, radius) = marker_style(true, true, &palette);
        assert_eq!(color, palette.accent_cyan.gamma_multiply(0.6));
        assert_ne!(color, palette.accent_cyan);
        assert_eq!(radius, SELECTED_MARKER_RADIUS_PX);
    }

    #[test]
    fn marker_style_dimmed_ordinary_aircraft_is_a_muted_amber_same_radius() {
        let palette = theme::Palette::for_theme(true);
        let (color, radius) = marker_style(false, true, &palette);
        assert_eq!(color, palette.accent_amber.gamma_multiply(0.6));
        assert_ne!(color, palette.accent_amber);
        assert_eq!(radius, MARKER_RADIUS_PX);
    }

    #[test]
    fn format_distance_switches_unit_and_conversion_with_the_toggle() {
        assert_eq!(format_distance(10.0, Units::Metric), "10.0 km");
        assert_eq!(format_distance(10.0, Units::Imperial), "6.2 mi");
    }

    #[test]
    fn marker_offset_north_is_straight_up() {
        // North (0deg) should be negative-y (up) with no x component.
        let offset = marker_offset(0.0, 25.0, 50.0, 100.0);
        assert!(offset.x.abs() < 0.001, "got {offset:?}");
        assert!((offset.y - -50.0).abs() < 0.001, "got {offset:?}");
    }

    #[test]
    fn marker_offset_east_is_straight_right() {
        // East (90deg) should be positive-x with no y component.
        let offset = marker_offset(90.0, 50.0, 50.0, 100.0);
        assert!((offset.x - 100.0).abs() < 0.001, "got {offset:?}");
        assert!(offset.y.abs() < 0.001, "got {offset:?}");
    }

    #[test]
    fn marker_offset_at_zero_distance_is_zero() {
        let offset = marker_offset(45.0, 0.0, 50.0, 100.0);
        assert!(offset.length() < 0.001, "got {offset:?}");
    }

    #[test]
    fn marker_offset_beyond_radius_clamps_to_full_rose_radius() {
        let offset = marker_offset(90.0, 999.0, 50.0, 100.0);
        assert!((offset.length() - 100.0).abs() < 0.001, "got {offset:?}");
    }

    // `the_one_icao_hex` itself is defined and tested in `main_list.rs`
    // (Story 2.2 review: moved there so Main List's own callout and this
    // module's marker coloring share one resolution, not two copies).

    /// Runs `render` across three synthetic frames on the same `Context` --
    /// hover, press, release -- mirroring `main_list.rs`'s own
    /// `simulate_click` helper (Story 1.5), which already worked out that a
    /// widget's hover state isn't available until the frame after it first
    /// exists, so collapsing this to two frames leaves clicks undetected.
    fn simulate_marker_click(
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
            render(
                ui,
                true,
                snapshot,
                observer_location,
                50.0,
                None,
                false,
                Units::Imperial,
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
            render(
                ui,
                true,
                snapshot,
                observer_location,
                50.0,
                None,
                false,
                Units::Imperial,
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
        let mut clicked_hex = None;
        let _ = ctx.run_ui(release, |ui| {
            clicked_hex = render(
                ui,
                true,
                snapshot,
                observer_location,
                50.0,
                None,
                false,
                Units::Imperial,
            );
        });
        clicked_hex
    }

    #[test]
    fn clicking_a_marker_returns_its_icao_hex() {
        let resolved = ObserverLocationState::Resolved(Location {
            latitude: 0.0,
            longitude: 0.0,
            altitude_m: None,
        });
        // ~25km due north of the observer -- roughly half of the 50km
        // detection radius used below, matching the marker position
        // empirically measured for this exact test setup: root `Ui` in a
        // fresh `egui::Context::default()` test harness allocates a
        // 10000x10000 region (egui's own test-default size), so a single
        // marker at bearing 0deg/half-radius lands at the region's center
        // plus (0, -2000).
        let snapshot = vec![entry(sample_aircraft("abc123", 0.225, 0.0))];
        let click_pos = egui::pos2(5000.0, 3000.0);

        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::empty());

        let clicked_hex = simulate_marker_click(&ctx, click_pos, &snapshot, &resolved);
        assert_eq!(clicked_hex.as_deref(), Some("abc123"));
    }

    #[test]
    fn clicking_empty_space_returns_none() {
        let resolved = ObserverLocationState::Resolved(Location {
            latitude: 0.0,
            longitude: 0.0,
            altitude_m: None,
        });
        let snapshot = vec![entry(sample_aircraft("abc123", 0.225, 0.0))];
        // Nowhere near the one marker at (5000, 3000).
        let click_pos = egui::pos2(9000.0, 9000.0);

        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::empty());

        let clicked_hex = simulate_marker_click(&ctx, click_pos, &snapshot, &resolved);
        assert_eq!(clicked_hex, None);
    }

    #[test]
    fn render_does_not_panic_for_any_state() {
        let resolved = ObserverLocationState::Resolved(Location {
            latitude: 0.0,
            longitude: 0.0,
            altitude_m: None,
        });
        let sample_snapshot = vec![entry(sample_aircraft("abc123", 0.05, 0.0))];

        let cases: [(Vec<AircraftWithPrediction>, ObserverLocationState); 4] = [
            (Vec::new(), ObserverLocationState::Pending),
            (Vec::new(), ObserverLocationState::Failed),
            (Vec::new(), resolved.clone()), // Empty rose
            (sample_snapshot, resolved),    // Populated rose
        ];

        for (snapshot, state) in cases {
            egui::__run_test_ui(|ui| {
                render(
                    ui,
                    true,
                    &snapshot,
                    &state,
                    50.0,
                    None,
                    false,
                    Units::Imperial,
                );
            });
        }
    }

    #[test]
    fn render_does_not_panic_when_dimmed() {
        let resolved = ObserverLocationState::Resolved(Location {
            latitude: 0.0,
            longitude: 0.0,
            altitude_m: None,
        });
        let snapshot = vec![entry(sample_aircraft("abc123", 0.05, 0.0))];

        egui::__run_test_ui(|ui| {
            render(
                ui,
                true,
                &snapshot,
                &resolved,
                50.0,
                None,
                true,
                Units::Imperial,
            );
        });
    }
}
