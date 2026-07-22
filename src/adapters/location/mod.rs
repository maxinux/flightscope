//! `LocationSource` implementations, in FR4 priority order: `manual` (user-
//! entered coordinates), `geoclue` (Geoclue2 via D-Bus), `gpsd` (GPSD via a
//! hand-rolled TCP/JSON client). The 4th FR4 fallback, an interactive map
//! pin, is deferred until Map View exists (FR15, v0.2+).

pub mod geoclue;
pub mod gpsd;
pub mod manual;
