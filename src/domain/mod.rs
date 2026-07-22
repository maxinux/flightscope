//! Pure domain logic: `NormalizedAircraft`, `PredictionEngine`, `VisibilityScore`.
//!
//! Zero I/O, zero knowledge of any specific provider, UI toolkit, or storage engine
//! (architecture AD-1). `NormalizedAircraft` is populated starting in Story 1.3
//! (the epics.md AC for that story explicitly says it normalizes provider
//! responses into `NormalizedAircraft` -- this comment previously and
//! incorrectly attributed it to Story 1.4, which only adds `VisibilityScore`).
//! `PredictionEngine` is Story 3.1's job.

/// A provider-agnostic aircraft record (architecture AD-3: nothing outside
/// `adapters/providers/*` should ever need a provider-specific shape).
///
/// **Scope boundary (Story 1.3):** `manufacturer`, `operator`, `origin`,
/// `destination`, and `airline` are always `None` for now -- ADS-B
/// Exchange's live position feed doesn't carry them (they need a separate
/// registry/route lookup this story doesn't build). Don't fabricate
/// placeholder values for these; a later story adds the enrichment source
/// Story 1.5's Detail Pane actually needs them for.
#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedAircraft {
    /// ICAO Hex identifier -- this record's identity.
    pub icao_hex: String,
    pub callsign: Option<String>,
    pub registration: Option<String>,
    pub aircraft_type: Option<String>,
    pub manufacturer: Option<String>,
    pub operator: Option<String>,
    pub origin: Option<String>,
    pub destination: Option<String>,
    pub airline: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    pub altitude_ft: Option<f64>,
    pub ground_speed_kt: Option<f64>,
    pub vertical_speed_fpm: Option<f64>,
    pub heading_deg: Option<f64>,
    pub squawk: Option<String>,
    pub category: Option<String>,
    pub data_timestamp: chrono::DateTime<chrono::Utc>,
}
