#![warn(clippy::all, rust_2018_idioms)]

//! FlightScope: a local-first aircraft-spotting desktop app.
//!
//! Hexagonal (ports & adapters) module layout — see `ARCHITECTURE-SPINE.md`:
//! - `domain`: pure logic (`NormalizedAircraft`, `PredictionEngine`, `VisibilityScore`), zero I/O.
//! - `ports`: trait definitions (`AircraftProvider`, `LocationSource`, `Cache`).
//! - `adapters`: driven adapters implementing the ports (providers, location, cache).
//! - `app`: the Aircraft State Manager — sole owner of mutable aircraft state.
//! - `ui`: the driving adapter — egui/eframe views.
//! - `config`: typed config, parsed once from TOML.

pub mod adapters;
pub mod app;
pub mod config;
pub mod domain;
pub mod ports;
pub mod ui;
