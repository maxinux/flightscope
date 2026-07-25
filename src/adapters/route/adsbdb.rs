//! `RouteLookup` implementation talking to `adsbdb.com`'s free, unauthenticated
//! callsign-to-route lookup API (Epic 6, Story 6.1).
//!
//! API shape verified live against the real service during this story's
//! creation (both the success and 404 paths were actually hit, not assumed
//! from docs alone) -- see the story file's Dev Notes for the exact response
//! bodies. MIT-licensed public project: https://github.com/mrjackwills/adsbdb

use std::time::Duration;

use crate::ports::{Route, RouteLookup, RouteLookupError};

const BASE_URL: &str = "https://api.adsbdb.com";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, serde::Deserialize)]
struct AdsbdbResponse {
    response: AdsbdbResponseInner,
}

#[derive(Debug, serde::Deserialize)]
struct AdsbdbResponseInner {
    flightroute: RawFlightRoute,
}

#[derive(Debug, serde::Deserialize)]
struct RawFlightRoute {
    airline: Option<RawAirline>,
    origin: RawAirport,
    destination: RawAirport,
}

#[derive(Debug, serde::Deserialize)]
struct RawAirline {
    name: Option<String>,
}

/// `icao_code`/`name` are kept `Option` here despite `adsbdb.com`'s docs
/// always returning both together when a route is found at all -- a
/// defensive parse so a genuinely malformed response maps to
/// `RouteLookupError::MalformedResponse` via `normalize()` rather than
/// failing the whole request at the `serde` layer with a less specific error.
#[derive(Debug, serde::Deserialize)]
struct RawAirport {
    icao_code: Option<String>,
    iata_code: Option<String>,
    name: Option<String>,
}

pub struct AdsbdbSource {
    client: reqwest::Client,
}

impl AdsbdbSource {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .unwrap_or_else(|err| {
                log::warn!(
                    "Failed to build a reqwest client with a custom timeout ({err}); falling back to reqwest's default client"
                );
                reqwest::Client::new()
            });
        Self { client }
    }
}

impl Default for AdsbdbSource {
    fn default() -> Self {
        Self::new()
    }
}

impl RouteLookup for AdsbdbSource {
    fn name(&self) -> &'static str {
        "adsbdb"
    }

    async fn lookup_route(&self, callsign: &str) -> Result<Route, RouteLookupError> {
        let trimmed = callsign.trim();
        // A real callsign is alphanumeric (ICAO/IATA convention); anything
        // else -- including characters that would otherwise be spliced
        // unencoded into the request URL below -- can't be a route we'd
        // ever find, so it's rejected the same cheap, no-network-call way
        // an empty callsign already is.
        if trimmed.is_empty() || !trimmed.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(RouteLookupError::NotFound);
        }

        let url = format!("{BASE_URL}/v0/callsign/{trimmed}");

        let response = self.client.get(&url).send().await.map_err(|err| {
            log::warn!("adsbdb request failed: {err}");
            RouteLookupError::Unavailable
        })?;

        // The 404 body is a different, incompatible JSON shape (a bare
        // string, not an object with `flightroute`) -- checked before any
        // attempt to parse the body as the success type.
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(RouteLookupError::NotFound);
        }

        if let Some(err) = map_error_status(response.status()) {
            return Err(err);
        }

        let parsed: AdsbdbResponse = response.json().await.map_err(|err| {
            log::warn!("Failed to parse adsbdb response: {err}");
            RouteLookupError::MalformedResponse
        })?;

        normalize(parsed.response.flightroute)
    }
}

/// Maps a response status to the error the caller should short-circuit on,
/// or `None` for a status this adapter should proceed to parse the body of.
/// The 404 "unknown callsign" case is handled by its own dedicated check in
/// `lookup_route` before this function is ever called -- `adsbdb.com`
/// documents no rate limiting, so unlike `adsb_exchange.rs`'s equivalent
/// there's no status-specific distinction to make here.
fn map_error_status(status: reqwest::StatusCode) -> Option<RouteLookupError> {
    if status.is_success() {
        None
    } else {
        Some(RouteLookupError::Unavailable)
    }
}

/// Missing `icao_code`/`name` on `origin` or `destination` maps to
/// `MalformedResponse` rather than being silently dropped -- unlike
/// `adsb_exchange.rs`'s `normalize`, there's no batch to preserve partial
/// results from here, just a single route.
fn normalize(raw: RawFlightRoute) -> Result<Route, RouteLookupError> {
    let origin_icao = non_empty(raw.origin.icao_code).ok_or(RouteLookupError::MalformedResponse)?;
    let origin_name = non_empty(raw.origin.name).ok_or(RouteLookupError::MalformedResponse)?;
    let destination_icao =
        non_empty(raw.destination.icao_code).ok_or(RouteLookupError::MalformedResponse)?;
    let destination_name =
        non_empty(raw.destination.name).ok_or(RouteLookupError::MalformedResponse)?;

    Ok(Route {
        origin_icao,
        origin_iata: non_empty(raw.origin.iata_code),
        origin_name,
        destination_icao,
        destination_iata: non_empty(raw.destination.iata_code),
        destination_name,
        airline_name: raw.airline.and_then(|airline| non_empty(airline.name)),
    })
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("current-thread runtime should build")
            .block_on(f)
    }

    #[test]
    fn name_is_adsbdb() {
        assert_eq!(AdsbdbSource::new().name(), "adsbdb");
    }

    #[test]
    fn lookup_route_with_empty_callsign_returns_not_found_without_any_network_call() {
        let source = AdsbdbSource::new();
        let result = block_on(source.lookup_route("   "));
        assert!(matches!(result, Err(RouteLookupError::NotFound)));
    }

    #[test]
    fn map_error_status_would_misclassify_404_as_unavailable_if_not_intercepted_first() {
        // Demonstrates why `lookup_route` must check for 404 *before* ever
        // calling `map_error_status`: the generic mapper has no special
        // case for it and would otherwise turn a common, expected "no
        // route on record" outcome into a misleading `Unavailable` error.
        assert!(matches!(
            map_error_status(reqwest::StatusCode::NOT_FOUND),
            Some(RouteLookupError::Unavailable)
        ));
    }

    #[test]
    fn lookup_route_with_a_non_alphanumeric_callsign_returns_not_found_without_any_network_call() {
        let source = AdsbdbSource::new();
        let result = block_on(source.lookup_route("UAL/123"));
        assert!(matches!(result, Err(RouteLookupError::NotFound)));
    }

    #[test]
    fn map_error_status_maps_non_success_to_unavailable() {
        assert!(matches!(
            map_error_status(reqwest::StatusCode::INTERNAL_SERVER_ERROR),
            Some(RouteLookupError::Unavailable)
        ));
        assert!(matches!(
            map_error_status(reqwest::StatusCode::BAD_GATEWAY),
            Some(RouteLookupError::Unavailable)
        ));
    }

    #[test]
    fn map_error_status_returns_none_for_success() {
        assert!(map_error_status(reqwest::StatusCode::OK).is_none());
    }

    /// Verified live response for `callsign=UAL123`.
    fn success_response() -> &'static str {
        r#"{"response":{"flightroute":{"callsign":"UAL123","callsign_icao":"UAL123","callsign_iata":"UA123","airline":{"name":"United Airlines","icao":"UAL","iata":"UA","country":"United States","country_iso":"US","callsign":"UNITED"},"origin":{"country_iso_name":"US","country_name":"United States","elevation":152,"iata_code":"ANC","icao_code":"PANC","latitude":61.1744,"longitude":-149.996002,"municipality":"Anchorage","name":"Ted Stevens Anchorage International Airport"},"destination":{"country_iso_name":"US","country_name":"United States","elevation":672,"iata_code":"ORD","icao_code":"KORD","latitude":41.9786,"longitude":-87.9048,"municipality":"Chicago","name":"Chicago O'Hare International Airport"}}}}"#
    }

    #[test]
    fn normalize_maps_a_full_route_with_airline_present() {
        let parsed: AdsbdbResponse =
            serde_json::from_str(success_response()).expect("sample response should parse");
        let route = normalize(parsed.response.flightroute).expect("full route should normalize");
        assert_eq!(route.origin_icao, "PANC");
        assert_eq!(route.origin_iata, Some("ANC".to_string()));
        assert_eq!(
            route.origin_name,
            "Ted Stevens Anchorage International Airport"
        );
        assert_eq!(route.destination_icao, "KORD");
        assert_eq!(route.destination_iata, Some("ORD".to_string()));
        assert_eq!(
            route.destination_name,
            "Chicago O'Hare International Airport"
        );
        assert_eq!(route.airline_name, Some("United Airlines".to_string()));
    }

    #[test]
    fn normalize_maps_a_route_with_a_null_airline() {
        let raw = RawFlightRoute {
            airline: None,
            origin: RawAirport {
                icao_code: Some("PANC".to_string()),
                iata_code: Some("ANC".to_string()),
                name: Some("Ted Stevens Anchorage International Airport".to_string()),
            },
            destination: RawAirport {
                icao_code: Some("KORD".to_string()),
                iata_code: Some("ORD".to_string()),
                name: Some("Chicago O'Hare International Airport".to_string()),
            },
        };
        let route = normalize(raw).expect("route with no airline should still normalize");
        assert_eq!(route.airline_name, None);
    }

    #[test]
    fn non_empty_trims_whitespace_off_a_non_empty_value() {
        assert_eq!(
            non_empty(Some("  KORD  ".to_string())),
            Some("KORD".to_string())
        );
    }

    #[test]
    fn non_empty_maps_a_whitespace_only_value_to_none() {
        assert_eq!(non_empty(Some("   ".to_string())), None);
    }

    #[test]
    fn normalize_maps_an_airport_with_no_iata_code_to_none() {
        let raw = RawFlightRoute {
            airline: None,
            origin: RawAirport {
                icao_code: Some("KXYZ".to_string()),
                iata_code: None,
                name: Some("Small Regional Airport".to_string()),
            },
            destination: RawAirport {
                icao_code: Some("KORD".to_string()),
                iata_code: Some("ORD".to_string()),
                name: Some("Chicago O'Hare International Airport".to_string()),
            },
        };
        let route = normalize(raw).expect("route should still normalize");
        assert_eq!(route.origin_iata, None);
    }

    #[test]
    fn normalize_maps_a_missing_origin_icao_code_to_malformed_response() {
        let raw = RawFlightRoute {
            airline: None,
            origin: RawAirport {
                icao_code: None,
                iata_code: None,
                name: Some("Some Airport".to_string()),
            },
            destination: RawAirport {
                icao_code: Some("KORD".to_string()),
                iata_code: Some("ORD".to_string()),
                name: Some("Chicago O'Hare International Airport".to_string()),
            },
        };
        let result = normalize(raw);
        assert!(matches!(result, Err(RouteLookupError::MalformedResponse)));
    }

    #[test]
    fn normalize_maps_a_missing_destination_name_to_malformed_response() {
        let raw = RawFlightRoute {
            airline: None,
            origin: RawAirport {
                icao_code: Some("PANC".to_string()),
                iata_code: Some("ANC".to_string()),
                name: Some("Ted Stevens Anchorage International Airport".to_string()),
            },
            destination: RawAirport {
                icao_code: Some("KORD".to_string()),
                iata_code: Some("ORD".to_string()),
                name: None,
            },
        };
        let result = normalize(raw);
        assert!(matches!(result, Err(RouteLookupError::MalformedResponse)));
    }
}
