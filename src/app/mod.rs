//! The Aircraft State Manager.
//!
//! Sole writer of aircraft state (architecture AD-2): owns all
//! source-fallback decisions (location, provider failover), publishes the
//! single `DataSourceStatus` value every UI surface reads from, and is the
//! sole writer of config mutations (AD-7). This story (1.2) only introduces
//! location-fallback orchestration -- no `AircraftStateManager` struct yet,
//! Story 1.3+ grows one when there's actual aircraft state to manage.

use crate::ports::{Location, LocationError, LocationSource};

/// All `LocationSource` attempts that failed, in the order they were tried
/// -- so a caller can see all sources were tried and why each failed, not
/// just the last one (architecture AD-2: `app/` owns the full fallback
/// decision, so `app/` is where the full attempt history belongs).
#[derive(Debug)]
pub struct LocationResolutionError {
    pub attempts: Vec<(&'static str, LocationError)>,
}

impl std::fmt::Display for LocationResolutionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no location resolved after trying: ")?;
        for (i, (name, err)) in self.attempts.iter().enumerate() {
            if i > 0 {
                write!(f, ", ")?;
            }
            write!(f, "{name} ({err})")?;
        }
        Ok(())
    }
}

impl std::error::Error for LocationResolutionError {}

/// Tries each source in `sources`, in the given (priority) order, returning
/// the first successful `Location`. If every source fails, returns a
/// `LocationResolutionError` carrying every attempt's name and error --
/// never just the last one. No caching/memoization: calling this again
/// re-attempts every source from scratch, which is what "falls back without
/// requiring a restart" (FR4) needs.
pub fn resolve_location(
    sources: &[Box<dyn LocationSource>],
) -> Result<Location, LocationResolutionError> {
    let mut attempts = Vec::with_capacity(sources.len());
    for source in sources {
        match source.fetch() {
            Ok(location) => return Ok(location),
            Err(err) => attempts.push((source.name(), err)),
        }
    }
    Err(LocationResolutionError { attempts })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeSource {
        name: &'static str,
        result: fn() -> Result<Location, LocationError>,
    }

    impl LocationSource for FakeSource {
        fn name(&self) -> &'static str {
            self.name
        }
        fn fetch(&self) -> Result<Location, LocationError> {
            (self.result)()
        }
    }

    fn ok_location() -> Result<Location, LocationError> {
        Ok(Location {
            latitude: 1.0,
            longitude: 2.0,
            altitude_m: None,
        })
    }

    fn unavailable() -> Result<Location, LocationError> {
        Err(LocationError::Unavailable)
    }

    fn not_configured() -> Result<Location, LocationError> {
        Err(LocationError::NotConfigured)
    }

    #[test]
    fn first_source_succeeding_short_circuits() {
        // A source that would panic if called proves the second source was
        // never reached.
        struct PanicsIfCalled;
        impl LocationSource for PanicsIfCalled {
            fn name(&self) -> &'static str {
                "panics_if_called"
            }
            fn fetch(&self) -> Result<Location, LocationError> {
                panic!("second source should not be called when the first succeeds");
            }
        }

        let sources: Vec<Box<dyn LocationSource>> = vec![
            Box::new(FakeSource {
                name: "first",
                result: ok_location,
            }),
            Box::new(PanicsIfCalled),
        ];
        let location = resolve_location(&sources).expect("first source should resolve");
        assert_eq!(location.latitude, 1.0);
        assert_eq!(location.longitude, 2.0);
    }

    #[test]
    fn first_fails_second_succeeds() {
        let sources: Vec<Box<dyn LocationSource>> = vec![
            Box::new(FakeSource {
                name: "manual",
                result: not_configured,
            }),
            Box::new(FakeSource {
                name: "geoclue",
                result: ok_location,
            }),
        ];
        let location = resolve_location(&sources).expect("second source should resolve");
        assert_eq!(location.latitude, 1.0);
    }

    #[test]
    fn all_fail_returns_full_attempt_history() {
        let sources: Vec<Box<dyn LocationSource>> = vec![
            Box::new(FakeSource {
                name: "manual",
                result: not_configured,
            }),
            Box::new(FakeSource {
                name: "geoclue",
                result: unavailable,
            }),
            Box::new(FakeSource {
                name: "gpsd",
                result: unavailable,
            }),
        ];
        let err = resolve_location(&sources).expect_err("all sources fail, should error");
        assert_eq!(err.attempts.len(), 3);
        assert_eq!(err.attempts[0].0, "manual");
        assert!(matches!(err.attempts[0].1, LocationError::NotConfigured));
        assert_eq!(err.attempts[1].0, "geoclue");
        assert_eq!(err.attempts[2].0, "gpsd");
    }

    #[test]
    fn resolving_again_reattempts_every_source_no_caching() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static CALLS: AtomicU32 = AtomicU32::new(0);

        struct CountingSource;
        impl LocationSource for CountingSource {
            fn name(&self) -> &'static str {
                "counting"
            }
            fn fetch(&self) -> Result<Location, LocationError> {
                CALLS.fetch_add(1, Ordering::SeqCst);
                unavailable()
            }
        }

        let sources: Vec<Box<dyn LocationSource>> = vec![Box::new(CountingSource)];
        let _ = resolve_location(&sources);
        let _ = resolve_location(&sources);
        assert_eq!(
            CALLS.load(Ordering::SeqCst),
            2,
            "no restart required (FR4) -- calling resolve_location again must re-try, not reuse a cached failure"
        );
    }
}
