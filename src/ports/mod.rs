//! Port trait definitions: `AircraftProvider`, `LocationSource`, `Cache`.
//!
//! The domain and app layer depend on these traits, never on concrete adapters
//! (architecture AD-1, AD-3). `AircraftProvider` (Story 1.3) and `Cache`
//! (Story 3.3) are still stubs; `LocationSource` is populated in Story 1.2.

/// A resolved observer location. `altitude_m` is optional -- not every
/// source reports it (e.g. a 2D GPS fix, or a user who only entered lat/lon).
#[derive(Debug, Clone, PartialEq)]
pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
    pub altitude_m: Option<f64>,
}

/// `LocationSource`'s own dedicated error type -- not `ProviderError` or
/// `CacheError` reused. Architecture AD-6 fixed exactly this mistake for
/// `Cache` (conflating error types across unrelated ports); don't
/// reintroduce it here.
#[derive(Debug)]
pub enum LocationError {
    /// The source has no configured/available data to try (e.g. `ManualSource`
    /// with no `location` set in config) -- distinct from `Unavailable`,
    /// which means the source *tried* and failed.
    NotConfigured,
    /// The source's underlying service (D-Bus daemon, TCP server) could not
    /// be reached, timed out, or is not running.
    Unavailable,
    /// The source was reachable but the user/system denied access (e.g. a
    /// Geoclue polkit consent prompt was declined).
    PermissionDenied,
    /// Any other failure mode, with a human-readable description.
    Other(String),
}

impl std::fmt::Display for LocationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LocationError::NotConfigured => write!(f, "not configured"),
            LocationError::Unavailable => write!(f, "unavailable"),
            LocationError::PermissionDenied => write!(f, "permission denied"),
            LocationError::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for LocationError {}

/// A source of observer location. Synchronous/blocking, not async -- see
/// architecture AD-5: async is scoped to provider I/O + the refresh loop,
/// not this one-shot startup fetch.
pub trait LocationSource {
    fn name(&self) -> &'static str;
    fn fetch(&self) -> Result<Location, LocationError>;
}
