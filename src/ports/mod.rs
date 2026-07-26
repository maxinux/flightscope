//! Port trait definitions: `AircraftProvider`, `LocationSource`, `Cache`.
//!
//! The domain and app layer depend on these traits, never on concrete adapters
//! (architecture AD-1, AD-3). `LocationSource` is populated in Story 1.2,
//! `AircraftProvider` in Story 1.3, `Cache` in Story 3.3.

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
/// precedent `LocationError` set) -- not `LocationError` or `CacheError`
/// reused. Exactly these three variants, named verbatim by the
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

/// `Cache`'s own dedicated error type (AD-6 discipline, same precedent
/// `LocationError`/`ProviderError` set) -- never conflated with
/// `ProviderError`, so `app/`'s error handling for "a data source failed"
/// and "the cache failed" stay distinguishable.
#[derive(Debug)]
pub enum CacheError {
    /// The database file/connection could not be opened or reached, with a
    /// human-readable description (e.g. permission denied, disk full) --
    /// without this detail, every open failure would otherwise log as the
    /// same bare "unavailable", indistinguishable from each other.
    Unavailable(String),
    /// A specific read/write query failed, with a human-readable description.
    QueryFailed(String),
}

impl std::fmt::Display for CacheError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CacheError::Unavailable(msg) => write!(f, "unavailable: {msg}"),
            CacheError::QueryFailed(msg) => write!(f, "query failed: {msg}"),
        }
    }
}

impl std::error::Error for CacheError {}

/// A latest-snapshot-shaped local cache for aircraft metadata (architecture
/// AD-6): one row per aircraft (keyed by ICAO Hex), upsert semantics -- never
/// a time-series/track log. Synchronous, not async -- unlike
/// `AircraftProvider::fetch`, matching `LocationSource::fetch`'s pattern
/// instead, because the SQLite adapter backing this port (`rusqlite`) is
/// itself synchronous by design (architecture Stack: "synchronous is fine
/// for a single-user desktop app").
pub trait Cache {
    /// Inserts or updates the cached row for `aircraft.icao_hex`. A second
    /// call for the same `icao_hex` updates the existing row rather than
    /// creating a duplicate.
    fn upsert_aircraft(&self, aircraft: &NormalizedAircraft) -> Result<(), CacheError>;
    /// Looks up a previously-cached aircraft by ICAO Hex. `Ok(None)` means
    /// "not cached yet" -- not an error.
    fn get_aircraft(&self, icao_hex: &str) -> Result<Option<NormalizedAircraft>, CacheError>;
    /// Returns every currently-cached aircraft, in no particular order.
    /// Story 3.4's provider-failure fallback needs the *whole* previously-seen
    /// list to reconstitute a snapshot -- a per-key `get_aircraft` lookup
    /// can't do that without already knowing every ICAO Hex to ask for.
    fn get_all_aircraft(&self) -> Result<Vec<NormalizedAircraft>, CacheError>;
}

/// A resolved flight route, looked up by callsign (Epic 6, Story 6.1) --
/// fills the origin/destination gap every `AircraftProvider` has left
/// `None` since Story 1.3 (route data has never been part of ADS-B
/// Exchange's or OpenSky's live-position feeds). Origin/destination ICAO
/// code and name are required (not `Option`) since the confirmed route-
/// lookup source always returns both together when a route is found at
/// all; `iata_code` stays `Option` since not every airport carries one.
/// `airline_name` is `Option` since a route can be found with no airline
/// on record. `airline_iata`/`airline_icao` (Story 8.1) are the airline's own
/// codes, alongside its name, in the same source response -- used to key
/// airline-logo artwork (`LogoLookup`), independent of `airline_name`'s own
/// presence/absence.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub origin_icao: String,
    pub origin_iata: Option<String>,
    pub origin_name: String,
    pub destination_icao: String,
    pub destination_iata: Option<String>,
    pub destination_name: String,
    pub airline_name: Option<String>,
    pub airline_iata: Option<String>,
    pub airline_icao: Option<String>,
}

/// `RouteLookup`'s own dedicated error type (AD-6 discipline, same
/// precedent `LocationError`/`ProviderError`/`CacheError` already set) --
/// never conflated with another port's error. `NotFound` is distinct from
/// `Unavailable`: a route genuinely not being on record (common for GA,
/// military, and some cargo callsigns) is an expected outcome, not a
/// failure of the lookup service itself.
#[derive(Debug)]
pub enum RouteLookupError {
    /// The callsign has no route on record -- not a failure, a common,
    /// expected outcome the caller must handle gracefully.
    NotFound,
    /// The lookup service could not be reached, timed out, or is not
    /// running.
    Unavailable,
    /// The lookup service responded, but the response couldn't be parsed
    /// into the expected shape.
    MalformedResponse,
}

impl std::fmt::Display for RouteLookupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RouteLookupError::NotFound => write!(f, "not found"),
            RouteLookupError::Unavailable => write!(f, "unavailable"),
            RouteLookupError::MalformedResponse => write!(f, "malformed response"),
        }
    }
}

impl std::error::Error for RouteLookupError {}

/// A source of flight routes, keyed by callsign (Epic 6, Story 6.1). `impl
/// Future` (not `async fn` sugar), matching `AircraftProvider::fetch`'s
/// exact shape and reasoning -- avoids `warn(async_fn_in_trait)` on this
/// `pub` trait.
pub trait RouteLookup {
    fn name(&self) -> &'static str;
    fn lookup_route(
        &self,
        callsign: &str,
    ) -> impl std::future::Future<Output = Result<Route, RouteLookupError>>;
}

/// `LogoLookup`'s own dedicated error type (Story 8.1, AD-6 discipline, same
/// precedent `RouteLookupError`/`AircraftMetadataLookupError` already set).
///
/// Review patch: `NotFound` is for a syntactically-invalid `airline_iata`
/// (empty, non-alphanumeric) rejected *before* any network call -- the same
/// cheap, no-network-call-needed precedent `RouteLookup::lookup_route`
/// already establishes for an empty/non-alphanumeric callsign. It does
/// *not* mean "this airline genuinely has no logo": unlike route/metadata
/// lookups, the verified free logo source has no way to distinguish a real
/// logo from a generic placeholder for an unrecognized-but-valid-shaped
/// code (see `adapters/logos`' own doc comment) -- an unrecognized code
/// still resolves successfully with placeholder bytes, it never reaches
/// this variant.
#[derive(Debug)]
pub enum LogoLookupError {
    /// The airline IATA code itself is malformed (empty or not
    /// alphanumeric) -- rejected without ever making a network call.
    NotFound,
    /// The lookup service could not be reached, timed out, is not running,
    /// or responded with a non-success HTTP status.
    Unavailable,
    /// The lookup service responded with a success status, but the response
    /// body isn't valid image data.
    MalformedResponse,
}

impl std::fmt::Display for LogoLookupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LogoLookupError::NotFound => write!(f, "not found"),
            LogoLookupError::Unavailable => write!(f, "unavailable"),
            LogoLookupError::MalformedResponse => write!(f, "malformed response"),
        }
    }
}

impl std::error::Error for LogoLookupError {}

/// A source of airline logo image bytes, keyed by IATA code (Story 8.1).
/// Returns raw, still-encoded (e.g. PNG) bytes -- decoding into a renderable
/// texture is `ui/`'s job (via `egui_extras`), never this port's or its
/// adapter's, per AD-1's dependency direction (`ui/` depends on `app/`,
/// never the reverse; `app/`/`adapters/` never depend on `egui`).
pub trait LogoLookup {
    fn name(&self) -> &'static str;
    fn lookup_logo(
        &self,
        airline_iata: &str,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, LogoLookupError>>;
}

/// `RouteCache`'s own dedicated error type (AD-6 discipline, same
/// precedent `CacheError` already set) -- a route-cache failure and an
/// aircraft-cache failure must stay distinguishable to whatever calls
/// either.
#[derive(Debug)]
pub enum RouteCacheError {
    Unavailable(String),
    QueryFailed(String),
}

impl std::fmt::Display for RouteCacheError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RouteCacheError::Unavailable(msg) => write!(f, "unavailable: {msg}"),
            RouteCacheError::QueryFailed(msg) => write!(f, "query failed: {msg}"),
        }
    }
}

impl std::error::Error for RouteCacheError {}

/// A local cache of previously-looked-up routes, keyed by callsign (Epic 6,
/// Story 6.1). Deliberately "dumb" -- `get_route` returns the cached
/// timestamp alongside the `Route`, but this port applies no staleness/TTL
/// policy itself, the same "`app/` alone decides what counts as too old"
/// precedent `Cache::get_all_aircraft` already established (AD-2) for
/// aircraft-position cache fallback.
pub trait RouteCache {
    /// Inserts or updates the cached route for `callsign`. A second call
    /// for the same `callsign` updates the existing row rather than
    /// creating a duplicate.
    fn upsert_route(&self, callsign: &str, route: &Route) -> Result<(), RouteCacheError>;
    /// Looks up a previously-cached route by callsign, alongside when it
    /// was cached. `Ok(None)` means "not cached yet" -- not an error.
    fn get_route(
        &self,
        callsign: &str,
    ) -> Result<Option<(Route, chrono::DateTime<chrono::Utc>)>, RouteCacheError>;
}

/// Resolved aircraft identity metadata, looked up by ICAO hex/mode-S (Epic
/// 7, Story 7.1) -- fills the registration/manufacturer/type/owner gap every
/// `AircraftProvider` has left `None` (OpenSky never supplies any of these;
/// ADS-B Exchange supplies `registration`/`aircraft_type` only, never
/// `manufacturer`/`operator`). `registration` is required (not `Option`)
/// since every live-verified success response included it -- it's the field
/// this registry is fundamentally keyed by. The rest stay `Option` as a
/// disclosed, conservative choice: no live example showed one missing on a
/// record that did have a registration, but nothing in the docs guarantees
/// they're always present together (the same precedent `Route.origin_iata`
/// already set for an unverified-but-plausible gap). `registered_owner`
/// covers both the "owner" and "operator" concepts -- the lookup source
/// exposes only this one field for that idea, not two distinct ones.
/// `photo_url` is captured because it's free data on the same response, but
/// rendering an actual image is a distinct, out-of-scope effort.
#[derive(Debug, Clone, PartialEq)]
pub struct AircraftMetadata {
    pub registration: String,
    pub type_description: Option<String>,
    pub icao_type: Option<String>,
    pub manufacturer: Option<String>,
    pub registered_owner: Option<String>,
    pub photo_url: Option<String>,
}

/// `AircraftMetadataLookup`'s own dedicated error type (AD-6 discipline,
/// same precedent `RouteLookupError` already set) -- never conflated with
/// another port's error. `NotFound` is distinct from `Unavailable`: plenty
/// of real-world aircraft (foreign military, unregistered, or simply not in
/// this free registry) genuinely have no record, an expected outcome, not a
/// failure of the lookup service itself.
#[derive(Debug)]
pub enum AircraftMetadataLookupError {
    /// The ICAO hex has no metadata on record -- not a failure, a common,
    /// expected outcome the caller must handle gracefully.
    NotFound,
    /// The lookup service could not be reached, timed out, or is not
    /// running.
    Unavailable,
    /// The lookup service responded, but the response couldn't be parsed
    /// into the expected shape.
    MalformedResponse,
}

impl std::fmt::Display for AircraftMetadataLookupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AircraftMetadataLookupError::NotFound => write!(f, "not found"),
            AircraftMetadataLookupError::Unavailable => write!(f, "unavailable"),
            AircraftMetadataLookupError::MalformedResponse => write!(f, "malformed response"),
        }
    }
}

impl std::error::Error for AircraftMetadataLookupError {}

/// A source of aircraft identity metadata, keyed by ICAO hex/mode-S (Epic 7,
/// Story 7.1). `impl Future` (not `async fn` sugar), matching
/// `RouteLookup::lookup_route`'s exact shape and reasoning -- avoids
/// `warn(async_fn_in_trait)` on this `pub` trait.
pub trait AircraftMetadataLookup {
    fn name(&self) -> &'static str;
    fn lookup_metadata(
        &self,
        icao_hex: &str,
    ) -> impl std::future::Future<Output = Result<AircraftMetadata, AircraftMetadataLookupError>>;
}

/// `AircraftMetadataCache`'s own dedicated error type (AD-6 discipline, same
/// precedent `RouteCacheError` already set) -- a metadata-cache failure and
/// a route-cache/aircraft-cache failure must stay distinguishable to
/// whatever calls any of them.
#[derive(Debug)]
pub enum AircraftMetadataCacheError {
    Unavailable(String),
    QueryFailed(String),
}

impl std::fmt::Display for AircraftMetadataCacheError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AircraftMetadataCacheError::Unavailable(msg) => write!(f, "unavailable: {msg}"),
            AircraftMetadataCacheError::QueryFailed(msg) => write!(f, "query failed: {msg}"),
        }
    }
}

impl std::error::Error for AircraftMetadataCacheError {}

/// A local cache of previously-looked-up aircraft metadata, keyed by ICAO
/// hex (Epic 7, Story 7.1). Deliberately "dumb" -- `get_metadata` returns
/// the cached timestamp alongside the `AircraftMetadata`, but this port
/// applies no staleness/TTL policy itself, the same "`app/` alone decides
/// what counts as too old" precedent `RouteCache`/`Cache::get_all_aircraft`
/// already established (AD-2).
pub trait AircraftMetadataCache {
    /// Inserts or updates the cached metadata for `icao_hex`. A second call
    /// for the same `icao_hex` updates the existing row rather than
    /// creating a duplicate.
    fn upsert_metadata(
        &self,
        icao_hex: &str,
        metadata: &AircraftMetadata,
    ) -> Result<(), AircraftMetadataCacheError>;
    /// Looks up previously-cached metadata by ICAO hex, alongside when it
    /// was cached. `Ok(None)` means "not cached yet" -- not an error.
    fn get_metadata(
        &self,
        icao_hex: &str,
    ) -> Result<Option<(AircraftMetadata, chrono::DateTime<chrono::Utc>)>, AircraftMetadataCacheError>;
}
