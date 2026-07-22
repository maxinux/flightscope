//! `LocationSource` implementation reading a user-entered coordinate (FR4
//! priority 1).
//!
//! Takes an already-resolved `Option<Location>` rather than `&Config` --
//! adapters depend on domain/ports only (architecture AD-1); extracting the
//! manual location out of `Config` is the caller's job (`main.rs`, which is
//! allowed to know about config).

use crate::ports::{Location, LocationError, LocationSource};

pub struct ManualSource {
    location: Option<Location>,
}

impl ManualSource {
    pub fn new(location: Option<Location>) -> Self {
        Self { location }
    }
}

impl LocationSource for ManualSource {
    fn name(&self) -> &'static str {
        "manual"
    }

    fn fetch(&self) -> Result<Location, LocationError> {
        self.location.clone().ok_or(LocationError::NotConfigured)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_location_resolves() {
        let source = ManualSource::new(Some(Location {
            latitude: 51.5,
            longitude: -0.1,
            altitude_m: Some(35.0),
        }));
        let loc = source.fetch().expect("configured location should resolve");
        assert_eq!(loc.latitude, 51.5);
        assert_eq!(loc.longitude, -0.1);
        assert_eq!(loc.altitude_m, Some(35.0));
    }

    #[test]
    fn none_location_is_not_configured() {
        let source = ManualSource::new(None);
        assert!(matches!(source.fetch(), Err(LocationError::NotConfigured)));
    }

    #[test]
    fn name_is_manual() {
        let source = ManualSource::new(None);
        assert_eq!(source.name(), "manual");
    }
}
