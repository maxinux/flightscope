//! `LocationSource` implementation talking to `gpsd` over its plain-JSON
//! TCP protocol (FR4 priority 3).
//!
//! Hand-rolled deliberately: every published GPSD Rust crate was checked
//! against crates.io directly for this story (not just docs.rs) and none
//! clears the maintenance bar this project now insists on after the earlier
//! `geoclue-zbus` incident -- candidates were stale, had no verifiable
//! adoption, or required C bindings. Protocol per gpsd's own `gpsd_json(5)`
//! documentation, verified for this story.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::Duration;

use crate::ports::{Location, LocationError, LocationSource};

const GPSD_ADDR: &str = "127.0.0.1:2947";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const READ_TIMEOUT: Duration = Duration::from_secs(3);
/// Give up after this many non-TPV (or no-fix) lines rather than reading
/// forever if gpsd never produces a usable fix.
const MAX_LINES: usize = 50;

// `Option<T>` fields are implicitly optional under serde's derive (missing
// == None) without needing `#[serde(default)]` -- gpsd omits fields
// entirely rather than sending null, which this already handles.
#[derive(Debug, serde::Deserialize)]
struct GpsdMessage {
    class: String,
    mode: Option<u8>,
    lat: Option<f64>,
    lon: Option<f64>,
    #[serde(rename = "altHAE")]
    alt_hae: Option<f64>,
    alt: Option<f64>,
}

pub struct GpsdSource;

impl GpsdSource {
    pub fn new() -> Self {
        Self
    }

    fn fetch_inner(&self) -> std::io::Result<Option<Location>> {
        self.fetch_inner_at(GPSD_ADDR)
    }

    /// `addr` is injectable so tests can point at an ephemeral ("nothing is
    /// listening here") port instead of the hardcoded live gpsd port.
    fn fetch_inner_at(&self, addr: &str) -> std::io::Result<Option<Location>> {
        let addr: std::net::SocketAddr =
            addr.parse().expect("addr should be a valid socket address");
        let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)?;
        stream.set_read_timeout(Some(READ_TIMEOUT))?;
        let mut writer = stream.try_clone()?;
        writer.write_all(b"?WATCH={\"enable\":true,\"json\":true};\n")?;

        let reader = BufReader::new(stream);
        for line in reader.lines().take(MAX_LINES) {
            let line = line?;
            let Ok(msg) = serde_json::from_str::<GpsdMessage>(&line) else {
                continue; // not JSON we care about (or a message shape we don't model), keep reading
            };
            if msg.class != "TPV" {
                continue;
            }
            let Some(mode) = msg.mode else { continue };
            if mode < 2 {
                continue; // no fix yet
            }
            let (Some(latitude), Some(longitude)) = (msg.lat, msg.lon) else {
                continue; // TPV without a fix's lat/lon -- keep reading
            };
            let altitude_m = msg.alt_hae.or(msg.alt);
            return Ok(Some(Location {
                latitude,
                longitude,
                altitude_m,
            }));
        }
        Ok(None)
    }
}

impl Default for GpsdSource {
    fn default() -> Self {
        Self::new()
    }
}

impl LocationSource for GpsdSource {
    fn name(&self) -> &'static str {
        "gpsd"
    }

    fn fetch(&self) -> Result<Location, LocationError> {
        match self.fetch_inner() {
            Ok(Some(location)) => Ok(location),
            Ok(None) => Err(LocationError::Unavailable),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => Err(LocationError::Unavailable),
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                Err(LocationError::Unavailable)
            }
            Err(e) => Err(LocationError::Other(e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> GpsdMessage {
        serde_json::from_str(line).expect("test fixture should be valid JSON")
    }

    #[test]
    fn tpv_with_3d_fix_parses() {
        let msg =
            parse(r#"{"class":"TPV","mode":3,"lat":39.7392,"lon":-104.9903,"altHAE":1620.5}"#);
        assert_eq!(msg.class, "TPV");
        assert_eq!(msg.mode, Some(3));
        assert_eq!(msg.lat, Some(39.7392));
        assert_eq!(msg.lon, Some(-104.9903));
        assert_eq!(msg.alt_hae, Some(1620.5));
    }

    #[test]
    fn tpv_no_fix_mode_0_is_recognized_but_unusable() {
        let msg = parse(r#"{"class":"TPV","mode":0}"#);
        assert_eq!(msg.mode, Some(0));
        assert_eq!(msg.lat, None);
    }

    #[test]
    fn tpv_missing_lat_lon_fields_are_absent_not_null() {
        // gpsd omits fields entirely when unavailable rather than sending null.
        let msg = parse(r#"{"class":"TPV","mode":2}"#);
        assert_eq!(msg.lat, None);
        assert_eq!(msg.lon, None);
    }

    #[test]
    fn non_tpv_message_still_parses_class() {
        let msg = parse(r#"{"class":"VERSION","release":"3.25"}"#);
        assert_eq!(msg.class, "VERSION");
    }

    #[test]
    fn alt_falls_back_to_plain_alt_when_alt_hae_absent() {
        let msg = parse(r#"{"class":"TPV","mode":3,"lat":1.0,"lon":2.0,"alt":100.0}"#);
        assert_eq!(msg.alt_hae, None);
        assert_eq!(msg.alt, Some(100.0));
    }

    #[test]
    fn connection_refused_maps_to_unavailable() {
        // Bind an ephemeral port, then drop the listener immediately so
        // nothing is listening there -- connecting reliably fails with
        // ConnectionRefused without touching the real (hardcoded) gpsd port
        // or depending on the dev machine's network state.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        drop(listener);

        let source = GpsdSource::new();
        let err = source
            .fetch_inner_at(&addr.to_string())
            .expect_err("nothing listening, connect should fail");
        assert_eq!(err.kind(), std::io::ErrorKind::ConnectionRefused);
    }

    #[test]
    fn name_is_gpsd() {
        assert_eq!(GpsdSource::new().name(), "gpsd");
    }
}
