//! `LocationSource` implementation talking to Geoclue2 directly over D-Bus
//! via hand-written `zbus` proxy traits (FR4 priority 2).
//!
//! Deliberately **not** the `geoclue-zbus` wrapper crate -- architecture
//! AD-3/Stack: that crate is abandoned (no release since Jan 2022, pinned to
//! zbus's old major-2 API). Interface shape below verified against the
//! freedesktop.org Geoclue Reference Manual for this story.
//!
//! Uses `zbus`'s blocking API so this story does not need to introduce
//! `tokio` (that's Story 1.3's job, per architecture AD-5).

use std::thread::sleep;
use std::time::{Duration, Instant};

use zbus::blocking::Connection;
use zbus::proxy;
use zbus::zvariant::OwnedObjectPath;

use crate::ports::{Location, LocationError, LocationSource};

#[proxy(
    interface = "org.freedesktop.GeoClue2.Manager",
    default_service = "org.freedesktop.GeoClue2",
    default_path = "/org/freedesktop/GeoClue2/Manager"
)]
trait Manager {
    fn get_client(&self) -> zbus::Result<OwnedObjectPath>;
}

#[proxy(
    interface = "org.freedesktop.GeoClue2.Client",
    default_service = "org.freedesktop.GeoClue2"
)]
trait Client {
    fn start(&self) -> zbus::Result<()>;
    fn stop(&self) -> zbus::Result<()>;

    #[zbus(property)]
    fn location(&self) -> zbus::Result<OwnedObjectPath>;

    #[zbus(property)]
    fn set_desktop_id(&self, value: &str) -> zbus::Result<()>;
}

#[proxy(
    interface = "org.freedesktop.GeoClue2.Location",
    default_service = "org.freedesktop.GeoClue2"
)]
trait GeoclueLocation {
    #[zbus(property)]
    fn latitude(&self) -> zbus::Result<f64>;

    #[zbus(property)]
    fn longitude(&self) -> zbus::Result<f64>;

    #[zbus(property)]
    fn altitude(&self) -> zbus::Result<f64>;
}

/// Geoclue's `DesktopId` property is used by its polkit consent agent to
/// identify the requesting app -- set before `Start()`.
const DESKTOP_ID: &str = "flightscope";

/// Geoclue sets `Client.Location` to `"/"` until it has an actual fix
/// (freedesktop.org Geoclue2 Reference Manual) -- reading it once right
/// after `Start()` races the daemon, so poll until it changes.
const UNSET_LOCATION_PATH: &str = "/";
const LOCATION_POLL_INTERVAL: Duration = Duration::from_millis(500);
const LOCATION_TIMEOUT: Duration = Duration::from_secs(10);
/// Marks the `zbus::Error::Failure` raised by our own timeout so
/// `map_zbus_error` can recognize it (rather than a real D-Bus failure) and
/// map it to `Unavailable` instead of `Other`.
const LOCATION_TIMEOUT_MSG: &str = "flightscope: timed out waiting for a Geoclue location fix";

pub struct GeoclueSource;

impl GeoclueSource {
    pub fn new() -> Self {
        Self
    }

    fn fetch_inner(&self) -> zbus::Result<Location> {
        let conn = Connection::session()?;

        let manager = ManagerProxyBlocking::new(&conn)?;
        let client_path = manager.get_client()?;

        let client = ClientProxyBlocking::builder(&conn)
            .path(client_path)?
            .build()?;
        client.set_desktop_id(DESKTOP_ID)?;
        client.start()?;

        // Stop() is called unconditionally right after we know whether a
        // location path showed up (success or timeout/error) -- not only on
        // the success path -- so a failure here never leaks an active
        // Geoclue client session.
        let location_path_result = Self::wait_for_location(&client);
        let _ = client.stop();
        let location_path = location_path_result?;

        let location = GeoclueLocationProxyBlocking::builder(&conn)
            .path(location_path)?
            .build()?;

        let latitude = location.latitude()?;
        let longitude = location.longitude()?;
        // Altitude isn't always available depending on Geoclue's backend;
        // treat a non-finite value (NaN, which some backends report for
        // "unknown") as absent rather than a bogus reading.
        let altitude_m = location.altitude().ok().filter(|a| a.is_finite());

        Ok(Location {
            latitude,
            longitude,
            altitude_m,
        })
    }

    /// Polls `Client.Location` until it's set to a real object path or
    /// `LOCATION_TIMEOUT` elapses.
    fn wait_for_location(client: &ClientProxyBlocking<'_>) -> zbus::Result<OwnedObjectPath> {
        let deadline = Instant::now() + LOCATION_TIMEOUT;
        loop {
            let path = client.location()?;
            if path.as_str() != UNSET_LOCATION_PATH {
                return Ok(path);
            }
            if Instant::now() >= deadline {
                return Err(zbus::Error::Failure(LOCATION_TIMEOUT_MSG.to_string()));
            }
            sleep(LOCATION_POLL_INTERVAL);
        }
    }
}

impl Default for GeoclueSource {
    fn default() -> Self {
        Self::new()
    }
}

impl LocationSource for GeoclueSource {
    fn name(&self) -> &'static str {
        "geoclue"
    }

    fn fetch(&self) -> Result<Location, LocationError> {
        self.fetch_inner().map_err(map_zbus_error)
    }
}

/// Translates `zbus::Error` to this port's own error type at the adapter
/// boundary (architecture AD-1) -- callers never see a raw `zbus::Error`.
///
/// The `ServiceUnknown`/`NameHasNoOwner` branch was added after manually
/// running this against a real (Geoclue-less) desktop during this story's
/// Task 7 verification: that's the actual error zbus returns when the
/// `org.freedesktop.GeoClue2` service isn't registered on the bus at all
/// (the common case -- no daemon installed), and it was falling through to
/// `Other` with a raw D-Bus error string instead of the more useful
/// `Unavailable`.
fn map_zbus_error(err: zbus::Error) -> LocationError {
    match &err {
        zbus::Error::MethodError(name, _, _) if name.as_str().contains("AccessDenied") => {
            LocationError::PermissionDenied
        }
        zbus::Error::MethodError(name, _, _)
            if name.as_str().contains("ServiceUnknown")
                || name.as_str().contains("NameHasNoOwner") =>
        {
            LocationError::Unavailable
        }
        zbus::Error::InputOutput(_) => LocationError::Unavailable,
        // Our own `wait_for_location` timeout, not a real D-Bus failure --
        // Geoclue was reachable but never produced a fix in time.
        zbus::Error::Failure(msg) if msg == LOCATION_TIMEOUT_MSG => LocationError::Unavailable,
        _ => LocationError::Other(err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_is_geoclue() {
        assert_eq!(GeoclueSource::new().name(), "geoclue");
    }

    // GeoclueSource::fetch() itself cannot be meaningfully unit-tested
    // without a live D-Bus session bus + running geoclue daemon -- neither
    // is installed on this dev machine (verified during story creation).
    // The D-Bus I/O is intentionally isolated to fetch_inner()/this file so
    // the fallback *logic* in app::resolve_location (which IS tested) never
    // needs to touch D-Bus.
}
