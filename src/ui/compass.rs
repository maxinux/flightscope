//! Compass View (FR-13) -- nearby aircraft plotted around a compass rose
//! centered on the observer, a spatial alternative to Main List's numeric
//! ranking. Reuses `app::ranked_aircraft` and `main_list`'s Loading/Failed/
//! Empty state renderers directly rather than reimplementing them.
//!
//! **Explicit scope boundaries (not oversights):** a single hairline ring,
//! not the mockup's three range rings with distance labels and 30° tick
//! marks; no aircraft-roster sidebar. Epics.md's own AC text says "a
//! compass rose (hairline ring...)" -- singular -- and neither it nor
//! DESIGN.md's `components.compass-rose` token mention a roster; the
//! mockup's own embedded comment self-flags the roster as an unconfirmed
//! `ASSUMPTION`, not a spec requirement.

use std::collections::HashMap;

use eframe::egui;

use crate::app::{self, AircraftWithPrediction, ObserverLocationState, RankedAircraft};
use crate::config::Units;
use crate::domain;
use crate::ports::{AircraftMetadata, Route};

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

/// Fully-zoomed-out zoom factor -- at this value the effective radius used
/// by `marker_offset` equals the full configured `detection_radius_km`
/// (Story 8.3 AC #1/#4: "no zoom out past 100%" and the default a view
/// switch resets to).
pub(super) const MIN_ZOOM: f32 = 1.0;
/// Disclosed default -- no exact bound is specified anywhere. Chosen so the
/// tightest zoom still shows a >=20% slice of the configured radius
/// (`MIN_ZOOM / MAX_ZOOM == 0.2`), never a single unreadable point.
const MAX_ZOOM: f32 = 5.0;
/// Scroll-wheel zoom sensitivity -- disclosed default, chosen so a typical
/// multi-notch scroll gesture moves zoom by roughly 0.25-0.5, not a single
/// notch jumping straight from `MIN_ZOOM` to `MAX_ZOOM`.
const ZOOM_SCROLL_SENSITIVITY: f32 = 0.005;
/// Zoom step per `+`/`-` button click -- a round step distinct from the
/// finer scroll sensitivity above, so the buttons remain usable without a
/// scroll wheel (accessibility parity, since this app is mouse/keyboard
/// driven per EXPERIENCE.md, not scroll-only).
const ZOOM_BUTTON_STEP: f32 = 0.5;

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
    zoom: &mut f32,
    top_routes: &HashMap<String, Route>,
    resolved_metadata: &HashMap<String, AircraftMetadata>,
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

    let ranked = app::ranked_aircraft(
        aircraft_snapshot,
        observer.latitude,
        observer.longitude,
        detection_radius_km,
    );

    render_zoom_controls(ui, zoom);

    let side = rose_side(ui.available_width(), ui.available_height());
    let (rose_rect, rose_response) =
        ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
    let center = rose_rect.center();
    let rose_radius_px = side * ROSE_RADIUS_FRACTION;

    // Story 8.3 AC #1: scroll-to-zoom, gated on hovering the rose itself so
    // scrolling elsewhere on the Compass tab (nothing else is scrollable
    // there today, but this keeps the behavior self-scoped) never changes
    // zoom.
    if rose_response.hovered() {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y != 0.0 {
            *zoom = apply_zoom_delta(*zoom, scroll_y * ZOOM_SCROLL_SENSITIVITY);
        }
    }

    render_rose_frame(ui, &palette, center, rose_radius_px);

    if ranked.is_empty() {
        main_list::render_empty_state(ui, &palette, detection_radius_km);
        return None;
    }

    let the_one_hex = main_list::the_one_icao_hex(&ranked, selected_icao_hex);
    let mut clicked_hex: Option<String> = None;

    // Effective radius the zoom-adjusted mapping uses in place of the raw
    // configured `detection_radius_km` (AC #1). The `.max` guards a
    // divide-by-near-zero if `*zoom` were ever corrupted past `MAX_ZOOM` by
    // a future bug -- not reachable via this function's own input clamping,
    // purely defensive.
    let effective_radius_km = (detection_radius_km / *zoom as f64).max(f64::EPSILON);

    // Story 8.3 AC #2/#3: the persistent (non-hover) callsign label is
    // capped to the top `app::FIDS_TOP_N` eligible commercial aircraft by
    // Visibility Score -- computed once up front via the pure, directly
    // testable `select_labeled_icao_hexes` (review patch: the cap logic
    // was originally an inline running counter with only a panic-smoke
    // test, which couldn't catch an off-by-one or wrong-comparator bug in
    // the selection itself).
    let labeled_hexes =
        select_labeled_icao_hexes(&ranked, top_routes, resolved_metadata, app::FIDS_TOP_N);

    for entry in &ranked {
        let offset = marker_offset(
            entry.bearing_deg,
            entry.distance_km,
            effective_radius_km,
            rose_radius_px,
        );
        let marker_pos = center + offset;
        let is_the_one = entry.aircraft.icao_hex == the_one_hex;
        let (color, marker_radius) = marker_style(is_the_one, dimmed, &palette);
        ui.painter().circle_filled(marker_pos, marker_radius, color);

        if labeled_hexes.contains(&entry.aircraft.icao_hex.as_str()) {
            let label = entry.aircraft.callsign.as_deref().unwrap_or("—");
            ui.painter().text(
                marker_pos + egui::vec2(marker_radius + 4.0, 0.0),
                egui::Align2::LEFT_CENTER,
                label,
                theme::font_id_data(),
                palette.ink_secondary,
            );
        }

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
            // AC #8 (Story 2.2): hover-only, not always-on, unlike the
            // mockup's static illustration (see this file's module doc
            // comment). Independent of and coexists with the persistent
            // commercial-flight label above -- a labeled marker still shows
            // this (now redundant but harmless) tooltip on hover.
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

/// Renders the `-`/`+` zoom buttons and current zoom-factor readout above
/// the rose (Story 8.3 AC #1) -- a usable-without-a-scroll-wheel
/// alternative to `render`'s scroll-to-zoom handling, matching this app's
/// mouse/keyboard-driven (not scroll-only) interaction model per
/// EXPERIENCE.md.
fn render_zoom_controls(ui: &mut egui::Ui, zoom: &mut f32) {
    ui.horizontal(|ui| {
        if ui.small_button("-").clicked() {
            *zoom = apply_zoom_delta(*zoom, -ZOOM_BUTTON_STEP);
        }
        ui.label(format!("{zoom:.1}x"));
        if ui.small_button("+").clicked() {
            *zoom = apply_zoom_delta(*zoom, ZOOM_BUTTON_STEP);
        }
    });
}

/// Applies a zoom delta (positive zooms in, negative zooms out) and clamps
/// to `[MIN_ZOOM, MAX_ZOOM]` -- extracted so both the scroll-wheel and
/// button call sites share one tested clamp expression rather than
/// duplicating it (same "extract for testability" precedent this project
/// already established, e.g. Story 2.2's `marker_style`).
fn apply_zoom_delta(zoom: f32, delta: f32) -> f32 {
    (zoom + delta).clamp(MIN_ZOOM, MAX_ZOOM)
}

/// Whether `entry` is eligible for a persistent (non-hover) callsign label
/// (Story 8.3 AC #2): either its callsign has the shape of a typical
/// airline flight callsign, or it already has a resolved `Route`/
/// `AircraftMetadata` from this app's existing Stories 6.2/7.2/7.3
/// resolution. Eligibility is advisory -- it only feeds `render`'s label
/// cap, so a false positive here has no effect beyond a slightly different
/// set of markers getting labeled.
fn is_eligible_commercial_label(
    entry: &RankedAircraft,
    top_routes: &HashMap<String, Route>,
    resolved_metadata: &HashMap<String, AircraftMetadata>,
) -> bool {
    entry
        .aircraft
        .callsign
        .as_deref()
        .is_some_and(is_commercial_callsign)
        || top_routes.contains_key(&entry.aircraft.icao_hex)
        || resolved_metadata.contains_key(&entry.aircraft.icao_hex)
}

/// Selects the `icao_hex`es of the top `cap` eligible-for-a-persistent-label
/// aircraft in `ranked` (Story 8.3 AC #2/#3) -- extracted as a pure function
/// (review patch) so the cap-selection logic itself is directly assertable,
/// not just "doesn't panic": `ranked` is assumed already sorted descending
/// by Visibility Score (`app::ranked_aircraft`'s existing contract), so a
/// single `filter`+`take` over that order selects exactly the top `cap`
/// eligible entries without a second sort.
fn select_labeled_icao_hexes<'a>(
    ranked: &'a [RankedAircraft],
    top_routes: &HashMap<String, Route>,
    resolved_metadata: &HashMap<String, AircraftMetadata>,
    cap: usize,
) -> Vec<&'a str> {
    ranked
        .iter()
        .filter(|entry| is_eligible_commercial_label(entry, top_routes, resolved_metadata))
        .take(cap)
        .map(|entry| entry.aircraft.icao_hex.as_str())
        .collect()
}

/// Heuristic on callsign *shape*, not a real ICAO-airline-code lookup: 3
/// uppercase ASCII letters followed by 1-4 ASCII digits (e.g. `UAL123`),
/// matching real commercial callsigns already seen in this codebase's own
/// test fixtures (`"UAL123"`, `src/adapters/cache/sqlite.rs`), and
/// distinct from a GA tail-number callsign (`"N54321"` -- 1 letter + 5
/// digits, `src/adapters/providers/opensky.rs`), which this correctly
/// rejects. A novel/unlisted 3-letter prefix still passes -- fine, since
/// eligibility here is advisory (see `is_eligible_commercial_label`).
fn is_commercial_callsign(callsign: &str) -> bool {
    let bytes = callsign.as_bytes();
    if bytes.len() < 4 || bytes.len() > 7 {
        return false;
    }
    let (letters, digits) = bytes.split_at(3);
    letters.iter().all(u8::is_ascii_uppercase) && digits.iter().all(u8::is_ascii_digit)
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
///
/// `effective_radius_km` is the zoom-adjusted radius (Story 8.3 AC #1) --
/// `detection_radius_km / zoom` at the caller, not `detection_radius_km`
/// itself -- kept as a plain parameter so this function stays a pure,
/// easily-testable radius-to-fraction mapper regardless of where the
/// division happens.
fn marker_offset(
    bearing_deg: f64,
    distance_km: f64,
    effective_radius_km: f64,
    rose_radius_px: f32,
) -> egui::Vec2 {
    let distance_fraction = (distance_km / effective_radius_km).clamp(0.0, 1.0) as f32;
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
    use crate::app::{Location, RankedAircraft};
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

    #[test]
    fn marker_offset_responds_to_a_smaller_effective_radius_from_zoom() {
        // A marker at 60% of `detection_radius_km` (30km of 50km) would sit
        // *inside* the rose at zoom 1.0, but with the effective radius
        // halved (as at zoom == 2.0, `detection_radius_km / zoom == 25.0`),
        // it's now beyond the effective radius and clamps to the rose's
        // full edge -- proving the mapping actually responds to a smaller
        // effective radius, not just passing `detection_radius_km` through
        // unchanged.
        let effective_radius_km = 25.0; // detection_radius_km(50.0) / zoom(2.0)
        let offset = marker_offset(90.0, 30.0, effective_radius_km, 100.0);
        assert!((offset.length() - 100.0).abs() < 0.001, "got {offset:?}");
    }

    #[test]
    fn apply_zoom_delta_clamps_to_min_and_max() {
        assert_eq!(apply_zoom_delta(MIN_ZOOM, -10.0), MIN_ZOOM);
        assert_eq!(apply_zoom_delta(MAX_ZOOM, 10.0), MAX_ZOOM);
        assert_eq!(apply_zoom_delta(1.0, 0.5), 1.5);
    }

    #[test]
    fn is_commercial_callsign_accepts_typical_airline_shapes() {
        assert!(is_commercial_callsign("UAL123"));
        assert!(is_commercial_callsign("DAL45"));
        assert!(is_commercial_callsign("BAW9"));
    }

    #[test]
    fn is_commercial_callsign_rejects_non_airline_shapes() {
        assert!(!is_commercial_callsign("N54321")); // GA tail number
        assert!(!is_commercial_callsign("")); // empty
        assert!(!is_commercial_callsign("UAL")); // no digits
        assert!(!is_commercial_callsign("UA123")); // 2-letter prefix
        assert!(!is_commercial_callsign("UAL12345")); // too many digits
        assert!(!is_commercial_callsign("ual123")); // lowercase
    }

    fn sample_ranked_with_callsign(icao_hex: &str, callsign: Option<&str>) -> RankedAircraft {
        let mut ranked = sample_ranked(icao_hex, 0.0, 10.0);
        ranked.aircraft.callsign = callsign.map(str::to_string);
        ranked
    }

    #[test]
    fn is_eligible_commercial_label_true_for_commercial_shaped_callsign() {
        let entry = sample_ranked_with_callsign("abc123", Some("UAL123"));
        assert!(is_eligible_commercial_label(
            &entry,
            &HashMap::new(),
            &HashMap::new()
        ));
    }

    #[test]
    fn is_eligible_commercial_label_false_for_ga_tail_number_with_no_resolution() {
        let entry = sample_ranked_with_callsign("abc123", Some("N54321"));
        assert!(!is_eligible_commercial_label(
            &entry,
            &HashMap::new(),
            &HashMap::new()
        ));
    }

    #[test]
    fn is_eligible_commercial_label_true_when_route_is_resolved_despite_non_commercial_callsign() {
        let entry = sample_ranked_with_callsign("abc123", Some("N54321"));
        let mut top_routes = HashMap::new();
        top_routes.insert("abc123".to_string(), sample_route());
        assert!(is_eligible_commercial_label(
            &entry,
            &top_routes,
            &HashMap::new()
        ));
    }

    #[test]
    fn is_eligible_commercial_label_true_when_metadata_is_resolved_despite_no_callsign() {
        let entry = sample_ranked_with_callsign("abc123", None);
        let mut resolved_metadata = HashMap::new();
        resolved_metadata.insert("abc123".to_string(), sample_metadata());
        assert!(is_eligible_commercial_label(
            &entry,
            &HashMap::new(),
            &resolved_metadata
        ));
    }

    #[test]
    fn select_labeled_icao_hexes_caps_at_the_limit_in_ranked_order() {
        // `app::FIDS_TOP_N` + 2 eligible entries, all commercial-shaped --
        // more than the cap, mirroring `render`'s own already-sorted-by-
        // Visibility-Score `ranked` contract.
        let ranked: Vec<RankedAircraft> = (0..(app::FIDS_TOP_N + 2))
            .map(|i| sample_ranked_with_callsign(&format!("hex{i}"), Some(&format!("UAL{i}"))))
            .collect();

        let selected =
            select_labeled_icao_hexes(&ranked, &HashMap::new(), &HashMap::new(), app::FIDS_TOP_N);

        assert_eq!(selected.len(), app::FIDS_TOP_N);
        let expected: Vec<String> = (0..app::FIDS_TOP_N).map(|i| format!("hex{i}")).collect();
        assert_eq!(
            selected,
            expected.iter().map(String::as_str).collect::<Vec<_>>()
        );
    }

    #[test]
    fn select_labeled_icao_hexes_skips_ineligible_entries_without_consuming_the_cap() {
        let ranked = vec![
            sample_ranked_with_callsign("ga_aircraft", Some("N54321")), // ineligible
            sample_ranked_with_callsign("commercial", Some("UAL123")),  // eligible
        ];

        let selected =
            select_labeled_icao_hexes(&ranked, &HashMap::new(), &HashMap::new(), app::FIDS_TOP_N);

        assert_eq!(selected, vec!["commercial"]);
    }

    #[test]
    fn select_labeled_icao_hexes_returns_empty_when_nothing_is_eligible() {
        let ranked = vec![sample_ranked_with_callsign("ga_aircraft", Some("N54321"))];

        let selected =
            select_labeled_icao_hexes(&ranked, &HashMap::new(), &HashMap::new(), app::FIDS_TOP_N);

        assert!(selected.is_empty());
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

    // `the_one_icao_hex` itself is defined and tested in `main_list.rs`
    // (Story 2.2 review: moved there so Main List's own callout and this
    // module's marker coloring share one resolution, not two copies).

    /// Replicates `render`'s pre-rose layout (the zoom controls row, then
    /// the square rose allocation) without running the rest of `render`, so
    /// tests can compute the exact on-screen rose center/radius for a given
    /// `Context` instead of relying on a magic hardcoded pixel position --
    /// the zoom controls row (Story 8.3) consumes some vertical space above
    /// the rose, shifting its position by an amount that depends on font
    /// metrics, not a value this test module should hardcode.
    fn measure_rose_geometry(ctx: &egui::Context) -> (egui::Pos2, f32) {
        let mut geometry = (egui::Pos2::ZERO, 0.0_f32);
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut zoom = MIN_ZOOM;
            render_zoom_controls(ui, &mut zoom);
            let side = rose_side(ui.available_width(), ui.available_height());
            let (rose_rect, _) =
                ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
            geometry = (rose_rect.center(), side * ROSE_RADIUS_FRACTION);
        });
        geometry
    }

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
        let mut zoom = MIN_ZOOM;
        let top_routes = HashMap::new();
        let resolved_metadata = HashMap::new();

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
                &mut zoom,
                &top_routes,
                &resolved_metadata,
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
                &mut zoom,
                &top_routes,
                &resolved_metadata,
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
                &mut zoom,
                &top_routes,
                &resolved_metadata,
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
        // ~25km due north of the observer -- half of the 50km detection
        // radius used below (zoom starts at `MIN_ZOOM`, so effective radius
        // == detection radius).
        let snapshot = vec![entry(sample_aircraft("abc123", 0.225, 0.0))];

        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::empty());

        let (center, rose_radius_px) = measure_rose_geometry(&ctx);
        let offset = marker_offset(0.0, 25.0, 50.0, rose_radius_px);
        let click_pos = center + offset;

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

        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::empty());

        // Nowhere near the one marker (which sits above/left of center per
        // `clicking_a_marker_returns_its_icao_hex`) -- the far bottom-right
        // corner of the default 10000x10000 test-harness region is never
        // reachable by any marker at any zoom level.
        let click_pos = egui::pos2(9000.0, 9000.0);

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
            let mut zoom = MIN_ZOOM;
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
                    &mut zoom,
                    &HashMap::new(),
                    &HashMap::new(),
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
        let mut zoom = MIN_ZOOM;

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
                &mut zoom,
                &HashMap::new(),
                &HashMap::new(),
            );
        });
    }

    #[test]
    fn render_does_not_panic_with_more_eligible_commercial_aircraft_than_the_label_cap() {
        let resolved = ObserverLocationState::Resolved(Location {
            latitude: 0.0,
            longitude: 0.0,
            altitude_m: None,
        });
        // `app::FIDS_TOP_N` + 2 commercial-shaped-callsign aircraft, all
        // eligible for a label -- more than the cap, exercising Story 8.3
        // AC #3's "only the capped subset gets a label" path.
        let snapshot: Vec<AircraftWithPrediction> = (0..(app::FIDS_TOP_N + 2))
            .map(|i| {
                let mut aircraft =
                    sample_aircraft(&format!("hex{i}"), 0.01 * (i as f64 + 1.0), 0.0);
                aircraft.callsign = Some(format!("UAL{i}"));
                entry(aircraft)
            })
            .collect();
        let mut zoom = MIN_ZOOM;

        egui::__run_test_ui(|ui| {
            render(
                ui,
                true,
                &snapshot,
                &resolved,
                50.0,
                None,
                false,
                Units::Imperial,
                &mut zoom,
                &HashMap::new(),
                &HashMap::new(),
            );
        });
    }

    #[test]
    fn render_does_not_panic_across_the_zoom_range() {
        let resolved = ObserverLocationState::Resolved(Location {
            latitude: 0.0,
            longitude: 0.0,
            altitude_m: None,
        });
        let snapshot = vec![entry(sample_aircraft("abc123", 0.05, 0.0))];

        for mut zoom in [MIN_ZOOM, (MIN_ZOOM + MAX_ZOOM) / 2.0, MAX_ZOOM] {
            egui::__run_test_ui(|ui| {
                render(
                    ui,
                    true,
                    &snapshot,
                    &resolved,
                    50.0,
                    None,
                    false,
                    Units::Imperial,
                    &mut zoom,
                    &HashMap::new(),
                    &HashMap::new(),
                );
            });
        }
    }
}
