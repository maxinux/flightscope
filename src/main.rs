#![warn(clippy::all, rust_2018_idioms)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // hide console window on Windows in release

fn main() -> eframe::Result {
    env_logger::init(); // Log to stderr (if you run with `RUST_LOG=debug`).

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([900.0, 600.0])
        .with_min_inner_size([400.0, 300.0]);

    // The bundled icon is optional -- a decode failure shouldn't prevent the
    // app from starting, so log and fall back to no icon instead of panicking.
    match eframe::icon_data::from_png_bytes(&include_bytes!("../assets/icon-512.png")[..]) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(err) => log::warn!("Failed to load app icon, continuing without it: {err}"),
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "FlightScope",
        native_options,
        Box::new(|cc| Ok(Box::new(flightscope::ui::FlightScopeApp::new(cc)))),
    )
}
