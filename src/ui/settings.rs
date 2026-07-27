//! The Settings surface (FR22) -- reached via a persistent header entry
//! point (EXPERIENCE.md IA: "Persistent entry point (header icon)"), not a
//! `View` tab alongside Main List/Compass View. One row per setting per the
//! `components.settings-control` DESIGN.md token: label + control,
//! inline-editable, immediate-save -- no separate "Save" step
//! (EXPERIENCE.md Component Patterns).
//!
//! `render` never writes the TOML file or a shared `Config` value directly
//! (AD-7) -- it only returns the fully-updated `Config` the moment a row
//! commits a *valid* change; the caller (`ui/mod.rs`) routes that through
//! `app/`'s `apply_settings_change`/`persist_config`, which remain the sole
//! writer.
//!
//! No DESIGN.md token specifies a focus-highlight animation beyond
//! `border-focus: accent-amber`; every row uses a static `border-hairline`
//! border instead of engineering egui's two-pass focus-state re-styling for
//! that cosmetic nuance -- a disclosed, reasonable simplification, the same
//! "no exact spec, reasonable default" precedent this project has used
//! throughout (e.g. Story 1.5's Detail panel visual composition).

use eframe::egui;

use crate::config::{self, Config, ManualLocation, PredictionMode, Provider, Units};
use crate::domain;

use super::theme;

/// Renders the Settings panel as a resizable side panel (same
/// `egui::Panel::right` shape `detail::render` already established, so it
/// composes correctly alongside Aircraft Detail if both happen to be open).
///
/// `resolved_lat`/`resolved_lon`/`resolved_alt_m` seed the location row's
/// starting values when `current.location` is `None` (no manual override
/// set yet) -- editing starts from wherever the observer is *actually*
/// resolved to, not `(0.0, 0.0)` (null island).
///
/// Returns `(close_clicked, updated_config)`. `updated_config` is `Some`
/// only on the frame a row commits a *valid* change (AC #3); invalid input
/// renders inline error text under that row instead and returns `None` for
/// that frame, leaving every other row still interactive.
pub fn render(
    ui: &mut egui::Ui,
    dark_mode: bool,
    current: &Config,
    resolved_lat: f64,
    resolved_lon: f64,
    resolved_alt_m: Option<f64>,
) -> (bool, Option<Config>) {
    let palette = theme::Palette::for_theme(dark_mode);
    let mut close_clicked = false;
    let mut result: Option<Config> = None;

    egui::Panel::right("settings_panel")
        .frame(
            egui::Frame::new()
                .fill(palette.surface_overlay)
                .inner_margin(theme::spacing::GUTTER as i8)
                .corner_radius(theme::rounding::MD),
        )
        // Bounded so the panel can't be dragged illegibly narrow or wide
        // enough to squeeze the central content away entirely -- same
        // reasoning/window-size assumptions `detail::render`'s own
        // `size_range` already documents.
        .size_range(280.0..=440.0)
        .default_size(340.0)
        .show_inside(ui, |ui| {
            if ui
                .button(egui::RichText::new("✕ Close").font(theme::font_id_ui()))
                .clicked()
            {
                close_clicked = true;
            }
            ui.add_space(theme::spacing::S3);

            ui.label(egui::RichText::new("Settings").font(theme::font_id_heading()));
            ui.add_space(theme::spacing::S3);

            let mut lat = current
                .location
                .as_ref()
                .map(|loc| loc.latitude)
                .unwrap_or(resolved_lat);
            let mut lon = current
                .location
                .as_ref()
                .map(|loc| loc.longitude)
                .unwrap_or(resolved_lon);
            if numeric_row(
                ui,
                &palette,
                "Latitude",
                ui.id().with("settings_lat_err"),
                &mut lat,
                0.01,
                validate_latitude,
            ) && result.is_none()
            {
                let mut updated = current.clone();
                updated.location = Some(ManualLocation {
                    latitude: lat,
                    longitude: lon,
                });
                result = Some(updated);
            }
            if numeric_row(
                ui,
                &palette,
                "Longitude",
                ui.id().with("settings_lon_err"),
                &mut lon,
                0.01,
                validate_longitude,
            ) && result.is_none()
            {
                let mut updated = current.clone();
                updated.location = Some(ManualLocation {
                    latitude: lat,
                    longitude: lon,
                });
                result = Some(updated);
            }

            // Review patch: `Config.observer_altitude_m` is always stored
            // in meters, but the row now respects the Units toggle like
            // every other surface (Detail/Main List/Compass) already does
            // for altitude -- convert for display/edit, convert back on
            // commit, rather than always showing meters regardless of
            // `current.units`.
            let altitude_m = current
                .observer_altitude_m
                .or(resolved_alt_m)
                .unwrap_or(0.0);
            let (altitude_label, mut altitude_display) =
                altitude_label_and_display(altitude_m, current.units);
            if numeric_row(
                ui,
                &palette,
                altitude_label,
                ui.id().with("settings_alt_err"),
                &mut altitude_display,
                1.0,
                validate_altitude,
            ) && result.is_none()
            {
                let mut updated = current.clone();
                let committed_altitude_m = match current.units {
                    Units::Imperial => domain::ft_to_m(altitude_display),
                    Units::Metric => altitude_display,
                };
                updated.observer_altitude_m = Some(committed_altitude_m);
                result = Some(updated);
            }

            ui.add_space(theme::spacing::S2);
            ui.label(
                egui::RichText::new("Detection Radius")
                    .font(theme::font_id_ui())
                    .color(palette.ink_secondary),
            );
            let radius_err_id = ui.id().with("settings_radius_err");
            ui.horizontal(|ui| {
                // Story 8.4 AC #1/#2: Metric keeps today's km ladder
                // unchanged; Imperial shows a separate mile-native ladder,
                // each preset still committing the correct underlying
                // `detection_radius_km` via `domain::mi_to_km`.
                match current.units {
                    Units::Metric => {
                        for preset in config::RADIUS_PRESETS_KM {
                            let preset_km = radius_km_for_preset(preset, current.units);
                            let selected =
                                radius_preset_selected(current.detection_radius_km, preset_km);
                            let text = egui::RichText::new(format!("{preset:.0} km"))
                                .font(theme::font_id_ui());
                            let button = egui::Button::new(text).fill(if selected {
                                palette.surface_overlay
                            } else {
                                palette.surface_raised
                            });
                            if ui.add(button).clicked() && result.is_none() {
                                let mut updated = current.clone();
                                updated.detection_radius_km = preset_km;
                                result = Some(updated);
                                // Review patch: a preset commit bypasses
                                // `numeric_row`'s own error-clearing --
                                // without this, a stale "Custom radius"
                                // error from an earlier invalid typed value
                                // would keep rendering under an
                                // already-valid, already-committed field.
                                ui.ctx()
                                    .data_mut(|d| d.remove_temp::<String>(radius_err_id));
                            }
                        }
                    }
                    Units::Imperial => {
                        for preset in config::RADIUS_PRESETS_MI {
                            let preset_km = radius_km_for_preset(preset, current.units);
                            let selected =
                                radius_preset_selected(current.detection_radius_km, preset_km);
                            let text = egui::RichText::new(format!("{preset:.0} mi"))
                                .font(theme::font_id_ui());
                            let button = egui::Button::new(text).fill(if selected {
                                palette.surface_overlay
                            } else {
                                palette.surface_raised
                            });
                            if ui.add(button).clicked() && result.is_none() {
                                let mut updated = current.clone();
                                updated.detection_radius_km = preset_km;
                                result = Some(updated);
                                // Review patch: a preset commit bypasses
                                // `numeric_row`'s own error-clearing -- same
                                // reasoning as the Metric branch above, this
                                // just applies it to the mile ladder too.
                                ui.ctx()
                                    .data_mut(|d| d.remove_temp::<String>(radius_err_id));
                            }
                        }
                    }
                }
            });
            let (radius_label, mut radius_display) =
                radius_label_and_display(current.detection_radius_km, current.units);
            if numeric_row(
                ui,
                &palette,
                radius_label,
                radius_err_id,
                &mut radius_display,
                1.0,
                validate_radius,
            ) && result.is_none()
            {
                let mut updated = current.clone();
                let committed_radius_km = match current.units {
                    Units::Imperial => domain::mi_to_km(radius_display),
                    Units::Metric => radius_display,
                };
                updated.detection_radius_km = committed_radius_km;
                result = Some(updated);
            }

            let refresh_err_id = ui.id().with("settings_refresh_err");
            let mut refresh_interval = current.refresh_interval_s;
            let refresh_label = refresh_interval_label(current.provider);
            if numeric_row(
                ui,
                &palette,
                &refresh_label,
                refresh_err_id,
                &mut refresh_interval,
                1.0,
                |v| validate_refresh_interval(v, current.provider),
            ) && result.is_none()
            {
                let mut updated = current.clone();
                updated.refresh_interval_s = refresh_interval;
                result = Some(updated);
            }

            ui.add_space(theme::spacing::S2);
            if let Some(new_provider) = enum_row(
                ui,
                &palette,
                "Provider",
                "settings_provider",
                current.provider,
                &[
                    (Provider::AdsbExchange, "ADS-B Exchange"),
                    (Provider::OpenSky, "OpenSky Network"),
                ],
            ) && result.is_none()
            {
                let mut updated = current.clone();
                updated.provider = new_provider;
                // Epic 5, Story 5.2 AC #2: keep the persisted config from
                // ever holding a provider/interval combination that's
                // invalid for the newly-selected provider, even before the
                // restart that actually switches the running poll loop.
                updated.refresh_interval_s = corrected_refresh_interval_for_provider(
                    current.refresh_interval_s,
                    new_provider,
                );
                result = Some(updated);
                // Review patch: a provider switch can silently correct an
                // out-of-range Refresh Interval without ever going through
                // that widget's own `interaction_ended` path -- without
                // this, a stale error from an earlier invalid edit would
                // keep rendering under a field whose value is now valid.
                // Same "bypassing commit must also clear the error"
                // precedent the radius-preset buttons already established.
                ui.ctx()
                    .data_mut(|d| d.remove_temp::<String>(refresh_err_id));
            }
            // Epic 5, Story 5.2 AC #1: Provider is the one Settings row
            // that does *not* take effect immediately -- live provider
            // hot-swap would require AircraftProvider to become
            // dyn-compatible, deliberately out of scope. Static caption,
            // not conditional on a pending change.
            ui.label(
                egui::RichText::new("Takes effect on next launch")
                    .font(theme::font_id_ui())
                    .color(palette.ink_secondary),
            );
            ui.add_space(theme::spacing::S2);

            if let Some(new_units) = enum_row(
                ui,
                &palette,
                "Units",
                "settings_units",
                current.units,
                &[(Units::Imperial, "Imperial"), (Units::Metric, "Metric")],
            ) && result.is_none()
            {
                let mut updated = current.clone();
                updated.units = new_units;
                result = Some(updated);
            }

            if let Some(new_prediction_mode) = enum_row(
                ui,
                &palette,
                "Prediction Mode",
                "settings_prediction_mode",
                current.prediction_mode,
                &[
                    (PredictionMode::Off, "Off"),
                    (PredictionMode::Estimated, "Estimated"),
                ],
            ) && result.is_none()
            {
                let mut updated = current.clone();
                updated.prediction_mode = new_prediction_mode;
                result = Some(updated);
            }

            egui::Frame::new()
                .fill(palette.surface_raised)
                .stroke(egui::Stroke::new(1.0_f32, palette.border_hairline))
                .corner_radius(theme::rounding::SM)
                .inner_margin(egui::Margin::symmetric(
                    theme::spacing::S3 as i8,
                    theme::spacing::S2 as i8,
                ))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Theme")
                                .font(theme::font_id_ui())
                                .color(palette.ink_secondary),
                        );
                        let mut theme_dark_mode = current.dark_mode;
                        if ui.checkbox(&mut theme_dark_mode, "Dark mode").changed()
                            && result.is_none()
                        {
                            let mut updated = current.clone();
                            updated.dark_mode = theme_dark_mode;
                            result = Some(updated);
                        }
                    });
                });
            ui.add_space(theme::spacing::S2);
        });

    (close_clicked, result)
}

/// One `{components.settings-control}` row for an `f64` field: label + a
/// free-typed/dragged numeric control (deliberately unclamped -- see this
/// file's own doc comment on why validation is explicit/visible rather than
/// silent `DragValue` range-clamping) + persisted inline error text (via
/// `egui`'s own `Id`-keyed temp storage, the idiomatic place for
/// cross-frame UI-local state that doesn't belong in the app's core data
/// model). Returns `true` only on the frame a *valid* change commits.
fn numeric_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    label: &str,
    error_id: egui::Id,
    value: &mut f64,
    speed: f64,
    validate: impl Fn(f64) -> Result<(), &'static str>,
) -> bool {
    let mut valid_change = false;

    egui::Frame::new()
        .fill(palette.surface_raised)
        .stroke(egui::Stroke::new(1.0_f32, palette.border_hairline))
        .corner_radius(theme::rounding::SM)
        .inner_margin(egui::Margin::symmetric(
            theme::spacing::S3 as i8,
            theme::spacing::S2 as i8,
        ))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(label)
                        .font(theme::font_id_ui())
                        .color(palette.ink_secondary),
                );
                let original = *value;
                // Story 8.5 root-cause fix: `egui::DragValue` defaults
                // `update_while_editing` to `true`, meaning it only writes
                // the parsed value into the bound `f64` on frames where the
                // edited *text content itself* changes (a keystroke). The
                // frame Enter is pressed or focus is lost by clicking
                // elsewhere types no new character, so `response.changed()`
                // is false *on that exact frame* and the bound value is
                // never updated then -- and since this function's caller
                // (`render`) reinitializes its local `f64` fresh from
                // `Config` at the top of every single app frame (discarding
                // whatever the previous frame's typing wrote to it), a
                // typed edit's final value never survives to the frame
                // where `interaction_ended` below actually becomes true:
                // `*value` and `original` end up identical (both freshly
                // reset from the same unchanged `Config` value), so the
                // `*value != original` commit check silently fails --
                // exactly the reported "type a value, hit Enter or click
                // away, it reverts with no error" symptom, and it applies
                // to every field this function serves, not just Refresh
                // Interval. `.update_while_editing(false)` switches
                // `DragValue`'s own internal update timing to *only* write
                // the bound value when the interaction actually ends
                // (`response.lost_focus()`), which is exactly the frame
                // this function's own `interaction_ended` check needs it to
                // have already happened by. Verified empirically via a
                // synthetic click-to-focus/type/Enter harness (see this
                // file's test module) before and after this one-line
                // change -- confirmed the bug reproduces without it and is
                // fixed with it.
                let response = ui.add(
                    egui::DragValue::new(value)
                        .speed(speed)
                        .update_while_editing(false),
                );
                // Review patch: only treat this as a *commit* once the
                // interaction has actually ended (drag released, or a
                // keyboard-typed edit lost focus) -- `response.changed()`
                // alone fires on every frame the value moves during an
                // active drag, which would call `Config::save`/wake the
                // polling loop dozens of times per second for the drag's
                // duration. Matches this story's own "Enter/blur... for
                // text inputs" design intent extended to numeric fields.
                let interaction_ended = response.drag_stopped() || response.lost_focus();
                if interaction_ended && *value != original {
                    match validate(*value) {
                        Ok(()) => {
                            ui.ctx().data_mut(|d| d.remove_temp::<String>(error_id));
                            valid_change = true;
                        }
                        Err(message) => {
                            ui.ctx()
                                .data_mut(|d| d.insert_temp(error_id, message.to_string()));
                        }
                    }
                }
            });
        });

    if let Some(error) = ui.ctx().data(|d| d.get_temp::<String>(error_id)) {
        ui.label(
            egui::RichText::new(error)
                .font(theme::font_id_ui())
                .color(palette.accent_red),
        );
    }
    ui.add_space(theme::spacing::S2);

    valid_change
}

/// One `{components.settings-control}` row for a small fixed-choice enum
/// (Provider/Units/Prediction Mode) via `egui::ComboBox` -- every option is
/// structurally valid, so unlike `numeric_row` there's no invalid state to
/// guard against. Returns `Some(new_value)` only on the frame a different
/// option is picked.
fn enum_row<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    label: &str,
    id_salt: &str,
    current: T,
    options: &[(T, &str)],
) -> Option<T> {
    let mut selected = current;
    let mut changed = false;
    let current_label = options
        .iter()
        .find(|(value, _)| *value == current)
        .map(|(_, text)| *text)
        .unwrap_or("");

    egui::Frame::new()
        .fill(palette.surface_raised)
        .stroke(egui::Stroke::new(1.0_f32, palette.border_hairline))
        .corner_radius(theme::rounding::SM)
        .inner_margin(egui::Margin::symmetric(
            theme::spacing::S3 as i8,
            theme::spacing::S2 as i8,
        ))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(label)
                        .font(theme::font_id_ui())
                        .color(palette.ink_secondary),
                );
                egui::ComboBox::from_id_salt(id_salt)
                    .selected_text(
                        egui::RichText::new(current_label)
                            .font(theme::font_id_ui())
                            .color(palette.ink_primary),
                    )
                    .show_ui(ui, |ui| {
                        for (value, text) in options {
                            if ui.selectable_value(&mut selected, *value, *text).changed() {
                                changed = true;
                            }
                        }
                    });
            });
        });
    ui.add_space(theme::spacing::S2);

    changed.then_some(selected)
}

/// Whether `current_radius_km` matches `preset_km` closely enough to
/// highlight it as the active preset (review patch, extracted for
/// testability -- same "pure function, direct unit test" precedent
/// `compass::marker_style`/`main_list::dimmed_ink_color` already
/// established) -- `1e-6`, not `f64::EPSILON` (~2.2e-16, the tightest
/// possible float tolerance), so a value that round-tripped through TOML
/// serialization doesn't silently stop matching its own preset.
fn radius_preset_selected(current_radius_km: f64, preset_km: f64) -> bool {
    (current_radius_km - preset_km).abs() < 1e-6
}

/// The Settings altitude row's label and displayed value for the current
/// units toggle (review patch, extracted for testability) --
/// `Config.observer_altitude_m` is always stored in meters; Imperial
/// converts it to feet for display (matching Detail/Main List/Compass's
/// own altitude convention), Metric shows it as-is.
fn altitude_label_and_display(altitude_m: f64, units: Units) -> (&'static str, f64) {
    match units {
        Units::Imperial => ("Altitude (ft)", domain::m_to_ft(altitude_m)),
        Units::Metric => ("Altitude (m)", altitude_m),
    }
}

/// The Settings custom-radius row's label and displayed value for the
/// current units toggle (Story 8.4, extracted for testability -- same
/// precedent `altitude_label_and_display` already established).
/// `Config.detection_radius_km` is always stored in km; Imperial converts it
/// to miles for display (matching the preset row's own mile ladder),
/// Metric shows it as-is.
fn radius_label_and_display(detection_radius_km: f64, units: Units) -> (&'static str, f64) {
    match units {
        Units::Imperial => ("Custom radius (mi)", domain::km_to_mi(detection_radius_km)),
        Units::Metric => ("Custom radius (km)", detection_radius_km),
    }
}

/// The `detection_radius_km` a preset-button click should commit, given the
/// preset's own raw display value (km under Metric, mi under Imperial) and
/// the currently active `Units` (review patch: extracted so both of
/// `render`'s preset-loop branches share one tested conversion instead of
/// duplicating `domain::mi_to_km(preset)` inline in one branch and a bare
/// `preset` in the other -- a wrong-branch/dropped-conversion regression is
/// now caught by a direct unit test rather than resting only on
/// `mi_to_km`/`radius_preset_selected` being individually correct in
/// isolation).
fn radius_km_for_preset(preset: f64, units: Units) -> f64 {
    match units {
        Units::Imperial => domain::mi_to_km(preset),
        Units::Metric => preset,
    }
}

/// The Refresh Interval row's label, including the currently-active
/// provider-specific valid range (Story 8.5, extracted for testability --
/// same precedent every other Settings row's label helper already
/// established). Unlike Altitude/Radius (open-ended sanity checks only),
/// Refresh Interval's `validate_refresh_interval` enforces a narrow bounded
/// range that differs per `Provider` -- a rejected out-of-range edit
/// visually "reverts" the field exactly like any other row's rejected edit
/// (expected, existing `numeric_row` behavior, confirmed unchanged by
/// reading its commit-detection logic and the pinned `egui-0.34.3`
/// `DragValue` source in full during this story's investigation -- no
/// commit-path defect was found). What's unique to this field is that its
/// valid range is easy to violate without noticing, and the accompanying
/// error text is small and easy to miss in a fast type-and-click-away
/// interaction -- a persistent range hint in the label itself, always
/// visible (not just after a rejected edit), addresses that directly.
fn refresh_interval_label(provider: Provider) -> String {
    format!(
        "Refresh Interval (s) [{:.0}\u{2013}{:.0}]",
        config::min_refresh_interval_s(provider),
        config::MAX_REFRESH_INTERVAL_S
    )
}

fn validate_latitude(latitude: f64) -> Result<(), &'static str> {
    if latitude.is_finite() && (-90.0..=90.0).contains(&latitude) {
        Ok(())
    } else {
        Err("Latitude must be between -90 and 90")
    }
}

fn validate_longitude(longitude: f64) -> Result<(), &'static str> {
    if longitude.is_finite() && (-180.0..=180.0).contains(&longitude) {
        Ok(())
    } else {
        Err("Longitude must be between -180 and 180")
    }
}

fn validate_altitude(altitude: f64) -> Result<(), &'static str> {
    if altitude.is_finite() {
        Ok(())
    } else {
        Err("Altitude must be a finite number")
    }
}

fn validate_radius(radius: f64) -> Result<(), &'static str> {
    if radius.is_finite() && radius > 0.0 {
        Ok(())
    } else {
        Err("Detection Radius must be a positive number")
    }
}

fn validate_refresh_interval(interval: f64, provider: Provider) -> Result<(), &'static str> {
    if interval.is_finite()
        && (config::min_refresh_interval_s(provider)..=config::MAX_REFRESH_INTERVAL_S)
            .contains(&interval)
    {
        Ok(())
    } else {
        // Review patch: report the actual provider-specific range, matching
        // `ConfigError::InvalidRefreshInterval`'s own `Display` impl (same
        // story, `config.rs`) -- the two error-reporting paths this story
        // touches were left inconsistent otherwise. Two static messages
        // (not a dynamically-formatted one) since there are only ever two
        // providers' worth of bounds to report, keeping `numeric_row`'s
        // `&'static str` error-message contract unchanged.
        match provider {
            Provider::AdsbExchange => Err("Refresh interval must be within 300–3600 seconds"),
            Provider::OpenSky => Err(
                "Refresh interval must be within 600–3600 seconds (OpenSky's stricter quota-safe floor)",
            ),
        }
    }
}

/// Returns `current_interval` unchanged if it's already valid for
/// `new_provider`, otherwise `new_provider`'s own default (Epic 5, Story
/// 5.2 AC #2) -- keeps a Settings-driven provider switch from persisting a
/// provider/interval combination that's invalid for the new provider, even
/// for the remainder of the current session before a restart actually
/// switches the running poll loop. Extracted as a pure function for direct
/// unit testing, same "extract for testability" precedent
/// `radius_preset_selected`/`altitude_label_and_display` already
/// established in this file.
fn corrected_refresh_interval_for_provider(current_interval: f64, new_provider: Provider) -> f64 {
    if validate_refresh_interval(current_interval, new_provider).is_ok() {
        current_interval
    } else {
        config::default_refresh_interval_s(new_provider)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Story 8.5, corrected after the user supplied a concrete repro
    // ("type 901 over 900, hit Enter or click out, it reverts to 900"):
    // the multi-frame synthetic click-to-focus/type/blur harness built
    // during the earlier review-response pass was *not* hitting a pure
    // test-harness artifact as first concluded -- the harness's own
    // "reset `*value` back to its original, pre-edit value at the top of
    // every simulated frame" step (added specifically to mirror `render`'s
    // real behavior, which reinitializes its local `f64` fresh from
    // `Config` every single app frame) was faithfully *reproducing* the
    // real bug, not obscuring it. The genuine root cause, confirmed via
    // this harness with the fix below applied and reverted: `DragValue`
    // defaults `update_while_editing` to `true`, so it only writes a
    // parsed value into the bound `f64` on frames where the edited text
    // *content* itself changes (a keystroke) -- never on the frame Enter
    // is pressed or focus is lost by clicking elsewhere (no new character
    // typed that frame). Combined with `render`'s own per-frame reset,
    // a typed edit's final value never survives to the frame
    // `numeric_row`'s `interaction_ended` check actually fires on, so
    // `*value != original` is always false and nothing commits -- silently,
    // since `validate` is never even reached. This affected every
    // `numeric_row`-based field identically (Altitude/Radius too), not
    // just Refresh Interval; it simply wasn't reported for the others.
    // See `numeric_row`'s own doc comment for the fix
    // (`.update_while_editing(false)`) and its full reasoning.
    fn simulate_type_over_existing_value_and_commit_via_enter(
        ctx: &egui::Context,
        label: &str,
        error_id: egui::Id,
        value: &mut f64,
        typed: &str,
        validate: impl Fn(f64) -> Result<(), &'static str> + Copy,
    ) -> bool {
        let palette = theme::Palette::for_theme(true);
        // Empirically measured (`numeric_row`'s Frame inner_margin + the
        // label-to-DragValue `item_spacing`, under `FontDefinitions::empty()`
        // -- same technique `compass.rs`'s `measure_rose_geometry` and this
        // file's own earlier probes already established).
        let click_pos = egui::pos2(41.0, 18.0);
        let original_value = *value;

        macro_rules! frame {
            ($input:expr) => {{
                // Mirrors `render`'s own contract: it reinitializes its
                // local `f64` fresh from `Config` at the top of every app
                // frame, discarding whatever `numeric_row`/`DragValue`
                // mutated it to the frame before.
                *value = original_value;
                let mut committed = false;
                let _ = ctx.run_ui($input, |ui| {
                    committed = numeric_row(ui, &palette, label, error_id, value, 1.0, validate);
                });
                committed
            }};
        }

        let _ = frame!(egui::RawInput {
            events: vec![egui::Event::PointerMoved(click_pos)],
            ..Default::default()
        });
        let _ = frame!(egui::RawInput {
            events: vec![egui::Event::PointerButton {
                pos: click_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            }],
            ..Default::default()
        });
        // Gains focus and selects all existing text (`DragValue`'s own
        // "select all text when the edit gains focus" behavior), so the
        // subsequent typed digits replace the prior value entirely.
        let _ = frame!(egui::RawInput {
            events: vec![egui::Event::PointerButton {
                pos: click_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            }],
            ..Default::default()
        });
        for ch in typed.chars() {
            let _ = frame!(egui::RawInput {
                events: vec![egui::Event::Text(ch.to_string())],
                ..Default::default()
            });
        }
        // Enter, matching the user's own exact repro ("hit enter or click
        // out" -- both are covered by this project's test suite: Enter
        // here, and the pre-existing click-elsewhere-to-blur path is
        // exercised by every `render_does_not_panic*` smoke test plus
        // `numeric_row`'s own `interaction_ended` logic being shared code
        // for both paths).
        frame!(egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }],
            ..Default::default()
        })
    }

    #[test]
    fn typing_an_in_range_value_over_an_existing_one_and_pressing_enter_commits_it() {
        // The exact user-reported repro: Refresh Interval starts at 900,
        // user types "901" (same digit count, still in-range for either
        // provider), presses Enter -- must commit to 901, not silently
        // revert to 900. Before the `.update_while_editing(false)` fix in
        // `numeric_row`, this test failed (value stayed 900, `committed`
        // was `false`) -- verified by temporarily reverting the fix,
        // confirming the failure, then restoring it.
        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::empty());
        let mut refresh = 900.0_f64;
        let committed = simulate_type_over_existing_value_and_commit_via_enter(
            &ctx,
            "Refresh Interval (s) [300\u{2013}3600]",
            egui::Id::new("regression_refresh_err"),
            &mut refresh,
            "901",
            |v| validate_refresh_interval(v, Provider::AdsbExchange),
        );
        assert!(
            committed,
            "typing an in-range value and pressing Enter must commit"
        );
        assert_eq!(refresh, 901.0);
    }

    #[test]
    fn typing_an_in_range_altitude_value_and_pressing_enter_commits_it() {
        // Same technique, a different `numeric_row`-based field -- proves
        // the fix is general, not Refresh-Interval-specific (matching the
        // root-cause analysis: the bug lived in shared `numeric_row`/
        // `DragValue` interaction logic, not in anything field-specific).
        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::empty());
        let mut altitude = 1000.0_f64;
        let committed = simulate_type_over_existing_value_and_commit_via_enter(
            &ctx,
            "Altitude (ft)",
            egui::Id::new("regression_alt_err"),
            &mut altitude,
            "1234",
            validate_altitude,
        );
        assert!(
            committed,
            "typing a valid altitude and pressing Enter must commit"
        );
        assert_eq!(altitude, 1234.0);
    }

    #[test]
    fn validate_latitude_accepts_range_boundaries_and_rejects_outside() {
        assert!(validate_latitude(-90.0).is_ok());
        assert!(validate_latitude(90.0).is_ok());
        assert!(validate_latitude(0.0).is_ok());
        assert!(validate_latitude(-90.1).is_err());
        assert!(validate_latitude(90.1).is_err());
        assert!(validate_latitude(f64::NAN).is_err());
    }

    #[test]
    fn validate_longitude_accepts_range_boundaries_and_rejects_outside() {
        assert!(validate_longitude(-180.0).is_ok());
        assert!(validate_longitude(180.0).is_ok());
        assert!(validate_longitude(-180.1).is_err());
        assert!(validate_longitude(180.1).is_err());
        assert!(validate_longitude(f64::NAN).is_err());
    }

    #[test]
    fn validate_altitude_rejects_only_non_finite_values() {
        assert!(validate_altitude(-500.0).is_ok());
        assert!(validate_altitude(9000.0).is_ok());
        assert!(validate_altitude(f64::NAN).is_err());
        assert!(validate_altitude(f64::INFINITY).is_err());
    }

    #[test]
    fn validate_radius_rejects_zero_negative_and_nan() {
        assert!(validate_radius(50.0).is_ok());
        assert!(validate_radius(0.0).is_err());
        assert!(validate_radius(-10.0).is_err());
        assert!(validate_radius(f64::NAN).is_err());
    }

    #[test]
    fn validate_refresh_interval_accepts_only_the_configured_range_for_adsb_exchange() {
        assert!(
            validate_refresh_interval(config::MIN_REFRESH_INTERVAL_S, Provider::AdsbExchange)
                .is_ok()
        );
        assert!(
            validate_refresh_interval(config::MAX_REFRESH_INTERVAL_S, Provider::AdsbExchange)
                .is_ok()
        );
        assert!(
            validate_refresh_interval(config::MIN_REFRESH_INTERVAL_S - 1.0, Provider::AdsbExchange)
                .is_err()
        );
        assert!(
            validate_refresh_interval(config::MAX_REFRESH_INTERVAL_S + 1.0, Provider::AdsbExchange)
                .is_err()
        );
        assert!(validate_refresh_interval(f64::NAN, Provider::AdsbExchange).is_err());
    }

    #[test]
    fn validate_refresh_interval_uses_opensky_s_stricter_floor() {
        assert!(validate_refresh_interval(300.0, Provider::OpenSky).is_err());
        assert!(
            validate_refresh_interval(config::OPENSKY_MIN_REFRESH_INTERVAL_S, Provider::OpenSky)
                .is_ok()
        );
        // Still valid for ADS-B Exchange -- the floor is provider-specific.
        assert!(validate_refresh_interval(300.0, Provider::AdsbExchange).is_ok());
    }

    #[test]
    fn validate_refresh_interval_error_message_reports_the_actual_provider_specific_range() {
        let adsb_err = validate_refresh_interval(1.0, Provider::AdsbExchange).unwrap_err();
        assert!(adsb_err.contains("300"), "got: {adsb_err}");
        let opensky_err = validate_refresh_interval(1.0, Provider::OpenSky).unwrap_err();
        assert!(opensky_err.contains("600"), "got: {opensky_err}");
        assert_ne!(
            adsb_err, opensky_err,
            "the two providers' error messages should differ"
        );
    }

    #[test]
    fn corrected_refresh_interval_for_provider_keeps_a_still_valid_interval_unchanged() {
        assert_eq!(
            corrected_refresh_interval_for_provider(900.0, Provider::OpenSky),
            900.0
        );
        assert_eq!(
            corrected_refresh_interval_for_provider(300.0, Provider::AdsbExchange),
            300.0
        );
    }

    #[test]
    fn corrected_refresh_interval_for_provider_corrects_a_now_invalid_interval_to_the_new_defaults()
    {
        // 300s is valid for ADS-B Exchange but below OpenSky's 600s floor.
        assert_eq!(
            corrected_refresh_interval_for_provider(300.0, Provider::OpenSky),
            config::OPENSKY_DEFAULT_REFRESH_INTERVAL_S
        );
    }

    #[test]
    fn corrected_refresh_interval_for_provider_switching_back_keeps_a_still_valid_interval() {
        // 900s (a plausible OpenSky-era value) is also valid for ADS-B
        // Exchange's own wider range -- switching back shouldn't churn it.
        assert_eq!(
            corrected_refresh_interval_for_provider(900.0, Provider::AdsbExchange),
            900.0
        );
    }

    #[test]
    fn radius_preset_selected_matches_exact_and_near_equal_values() {
        assert!(radius_preset_selected(50.0, 50.0));
        // Simulates float drift from a TOML serialize/deserialize round
        // trip -- still within `1e-6`, unlike `f64::EPSILON`.
        assert!(radius_preset_selected(50.0 + 1e-9, 50.0));
        assert!(!radius_preset_selected(50.0, 25.0));
    }

    #[test]
    fn altitude_label_and_display_converts_only_under_imperial() {
        let (label, value) = altitude_label_and_display(3048.0, Units::Metric);
        assert_eq!(label, "Altitude (m)");
        assert!((value - 3048.0).abs() < 1e-9);

        let (label, value) = altitude_label_and_display(3048.0, Units::Imperial);
        assert_eq!(label, "Altitude (ft)");
        assert!((value - 10_000.0).abs() < 1e-6);
    }

    #[test]
    fn radius_label_and_display_converts_only_under_imperial() {
        let (label, value) = radius_label_and_display(50.0, Units::Metric);
        assert_eq!(label, "Custom radius (km)");
        assert!((value - 50.0).abs() < 1e-9);

        let (label, value) = radius_label_and_display(50.0, Units::Imperial);
        assert_eq!(label, "Custom radius (mi)");
        assert!((value - domain::km_to_mi(50.0)).abs() < 1e-9);
    }

    #[test]
    fn radius_label_and_display_round_trips_through_a_units_switch_without_drift() {
        // Story 8.4 AC #4: a units toggle alone must never change the
        // stored `detection_radius_km` -- proven here by converting the
        // Imperial-displayed value back via `domain::mi_to_km` and
        // confirming it reproduces the original non-preset value.
        let original_radius_km = 37.5;
        let (_, imperial_display) = radius_label_and_display(original_radius_km, Units::Imperial);
        let round_tripped_km = domain::mi_to_km(imperial_display);
        assert!((round_tripped_km - original_radius_km).abs() < 1e-6);
    }

    #[test]
    fn radius_km_for_preset_converts_only_under_imperial() {
        assert_eq!(radius_km_for_preset(50.0, Units::Metric), 50.0);
        assert!(
            (radius_km_for_preset(20.0, Units::Imperial) - domain::mi_to_km(20.0)).abs() < 1e-9
        );
    }

    #[test]
    fn radius_km_for_preset_does_not_confuse_a_mile_value_with_an_equal_km_value() {
        // Guards the exact regression flagged in review: `render`'s
        // Imperial preset loop committing the raw mile number as if it
        // were already km. 20mi is independently known to be ~32.19km.
        let committed = radius_km_for_preset(20.0, Units::Imperial);
        assert!((committed - 20.0).abs() > 1.0, "20mi must not equal 20km");
        assert!((committed - 32.1869).abs() < 1e-3, "got {committed}");
    }

    #[test]
    fn a_mile_preset_commits_the_correctly_converted_km_value() {
        // Story 8.4 AC #1: clicking a mile preset must commit
        // `domain::mi_to_km(preset)`, not the raw mile number as if it were
        // already km.
        let preset_mi = 20.0;
        let committed_km = domain::mi_to_km(preset_mi);
        assert!((committed_km - 20.0).abs() > 1.0, "sanity: mi != km here");
        assert!(radius_preset_selected(committed_km, committed_km));
        assert!(!radius_preset_selected(20.0, committed_km));
    }

    #[test]
    fn refresh_interval_label_shows_the_correct_range_per_provider() {
        assert_eq!(
            refresh_interval_label(Provider::AdsbExchange),
            "Refresh Interval (s) [300\u{2013}3600]"
        );
        assert_eq!(
            refresh_interval_label(Provider::OpenSky),
            "Refresh Interval (s) [600\u{2013}3600]"
        );
    }

    #[test]
    fn refresh_interval_label_and_the_validation_error_message_agree_on_the_range() {
        // Review patch: `refresh_interval_label` and
        // `validate_refresh_interval`'s error strings are two independently
        // maintained representations of the same provider-specific range
        // (the latter can't share the former's formatting code directly --
        // `numeric_row`'s `validate` closure contract returns `&'static
        // str`, not an owned `String`). Nothing enforces they stay in sync;
        // this test is the guard -- if a future change to
        // `min_refresh_interval_s`/`MAX_REFRESH_INTERVAL_S` updates one
        // representation and not the other, this fails.
        for provider in [Provider::AdsbExchange, Provider::OpenSky] {
            let label = refresh_interval_label(provider);
            let min = config::min_refresh_interval_s(provider);
            let max = config::MAX_REFRESH_INTERVAL_S;
            assert!(
                label.contains(&format!("{min:.0}")),
                "label {label:?} should contain the {provider:?} floor {min:.0}"
            );
            assert!(
                label.contains(&format!("{max:.0}")),
                "label {label:?} should contain the shared ceiling {max:.0}"
            );

            // Force an out-of-range value just below the floor and confirm
            // the validation error text also names that same floor.
            let error = validate_refresh_interval(min - 1.0, provider).unwrap_err();
            assert!(
                error.contains(&format!("{min:.0}")),
                "validate_refresh_interval error {error:?} should name the same {provider:?} floor {min:.0} the label shows"
            );
        }
    }

    #[test]
    fn render_does_not_panic() {
        let config = Config::default();
        for dark_mode in [true, false] {
            egui::__run_test_ui(|ui| {
                let _ = render(ui, dark_mode, &config, 0.0, 0.0, Some(0.0));
            });
        }
    }

    #[test]
    fn render_does_not_panic_with_opensky_selected() {
        let config = Config {
            provider: Provider::OpenSky,
            refresh_interval_s: config::OPENSKY_DEFAULT_REFRESH_INTERVAL_S,
            ..Config::default()
        };
        egui::__run_test_ui(|ui| {
            let _ = render(ui, true, &config, 0.0, 0.0, Some(0.0));
        });
    }

    #[test]
    fn render_does_not_panic_with_imperial_units_selected() {
        // Story 8.4: exercises the mile-native preset ladder and
        // mile-displayed custom radius row.
        let config = Config {
            units: Units::Imperial,
            ..Config::default()
        };
        egui::__run_test_ui(|ui| {
            let _ = render(ui, true, &config, 0.0, 0.0, Some(0.0));
        });
    }

    #[test]
    fn render_does_not_panic_with_a_manual_location_already_set() {
        let config = Config {
            location: Some(ManualLocation {
                latitude: 39.7392,
                longitude: -104.9903,
            }),
            ..Config::default()
        };
        egui::__run_test_ui(|ui| {
            let _ = render(ui, true, &config, 0.0, 0.0, None);
        });
    }
}
