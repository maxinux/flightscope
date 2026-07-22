//! Port trait definitions: `AircraftProvider`, `LocationSource`, `Cache`.
//!
//! The domain and app layer depend on these traits, never on concrete adapters
//! (architecture AD-1, AD-3). `Cache` (Story 3.3) is still a stub;
//! `LocationSource` is populated in Story 1.2, `AircraftProvider` in Story 1.3.

use crate::domain::NormalizedAircraft;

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

/// `AircraftProvider`'s own dedicated error type (AD-6 discipline, same
/// precedent `LocationError` set) -- not `LocationError` or a future
/// `CacheError` reused. Exactly these three variants, named verbatim by the
/// architecture's Consistency Conventions table. There is no
/// `PermissionDenied`-equivalent here (unlike `LocationError`); an
/// API-key/auth failure maps to `Unavailable`, a deliberate choice given
/// this fixed 3-variant enum.
#[derive(Debug)]
pub enum ProviderError {
    /// The provider's underlying service could not be reached, timed out,
    /// is not running, or rejected the request (including auth failures).
    Unavailable,
    /// The provider is reachable but is throttling this client (e.g. HTTP 429).
    RateLimited,
    /// The provider responded, but the response couldn't be parsed into the
    /// expected shape.
    MalformedResponse,
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProviderError::Unavailable => write!(f, "unavailable"),
            ProviderError::RateLimited => write!(f, "rate limited"),
            ProviderError::MalformedResponse => write!(f, "malformed response"),
        }
    }
}

impl std::error::Error for ProviderError {}

/// A source of live aircraft data. Query is parameterized by observer
/// location and search radius -- unlike `LocationSource::fetch()`, which
/// takes none, a provider fetch is inherently "aircraft near here."
///
/// `fetch` returns `impl Future` (the explicit desugared form, not `async
/// fn` sugar -- avoids `warn(async_fn_in_trait)` on this `pub` trait) so the
/// HTTP I/O is genuinely tokio-driven (AD-5), not just "runs on a thread
/// that happens to have a runtime." The returned future is deliberately not
/// `Send`-bounded -- `app/`'s polling loop uses a single-threaded
/// (`current_thread`) tokio runtime (Task 1), which doesn't require it.
/// `app/`'s `AircraftStateManager` is generic over `P: AircraftProvider`
/// rather than `Box<dyn AircraftProvider>` -- this story wires exactly one
/// provider (AC #6), no runtime-polymorphic fallback chain like
/// `LocationSource`'s `Vec<Box<dyn LocationSource>>` needs.
pub trait AircraftProvider {
    fn name(&self) -> &'static str;
    fn fetch(
        &self,
        latitude: f64,
        longitude: f64,
        radius_km: f64,
    ) -> impl std::future::Future<Output = Result<Vec<NormalizedAircraft>, ProviderError>>;
}
