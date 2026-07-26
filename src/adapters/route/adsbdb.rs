//! `RouteLookup` implementation talking to `adsbdb.com`'s free, unauthenticated
//! callsign-to-route lookup API (Epic 6, Story 6.1).
//!
//! API shape verified live against the real service during this story's
//! creation (both the success and 404 paths were actually hit, not assumed
//! from docs alone) -- see the story file's Dev Notes for the exact response
//! bodies. MIT-licensed public project: https://github.com/mrjackwills/adsbdb

use std::time::Duration;

use crate::ports::{
    AircraftMetadata, AircraftMetadataLookup, AircraftMetadataLookupError, Route, RouteLookup,
    RouteLookupError,
};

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
    /// `icao`/`iata` (Story 8.1) -- confirmed present in the real response
    /// alongside `name` (see this story's Dev Notes for the exact JSON), used
    /// to key `LogoLookup` artwork.
    icao: Option<String>,
    iata: Option<String>,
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

#[derive(Debug, serde::Deserialize)]
struct AdsbdbAircraftResponse {
    response: AdsbdbAircraftResponseInner,
}

#[derive(Debug, serde::Deserialize)]
struct AdsbdbAircraftResponseInner {
    aircraft: RawAircraft,
}

/// Only the fields `ports::AircraftMetadata` needs are declared here --
/// `mode_s`, `registered_owner_country_iso_name`, `registered_owner_country_name`,
/// `registered_owner_operator_flag_code`, and `url_photo_thumbnail` are all
/// out of this story's scope and left for `serde` to ignore (no
/// `deny_unknown_fields`).
#[derive(Debug, serde::Deserialize)]
struct RawAircraft {
    #[serde(rename = "type")]
    type_description: Option<String>,
    icao_type: Option<String>,
    manufacturer: Option<String>,
    registration: Option<String>,
    registered_owner: Option<String>,
    url_photo: Option<String>,
}

impl AircraftMetadataLookup for AdsbdbSource {
    fn name(&self) -> &'static str {
        "adsbdb"
    }

    async fn lookup_metadata(
        &self,
        icao_hex: &str,
    ) -> Result<AircraftMetadata, AircraftMetadataLookupError> {
        let normalized_hex = icao_hex.trim().to_lowercase();
        // A real mode-S hex is always exactly 6 hex digits (`0-9a-f`) --
        // tighter than `lookup_route`'s alphanumeric callsign guard, which
        // has no fixed length since callsigns vary -- and anything else,
        // including characters that would otherwise be spliced unencoded
        // into the request URL below, can't be a record we'd ever find, so
        // it's rejected the same cheap, no-network-call way an empty hex
        // already is.
        if normalized_hex.len() != 6 || !normalized_hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(AircraftMetadataLookupError::NotFound);
        }

        let url = format!("{BASE_URL}/v0/aircraft/{normalized_hex}");

        let response = self.client.get(&url).send().await.map_err(|err| {
            log::warn!("adsbdb aircraft request failed: {err}");
            AircraftMetadataLookupError::Unavailable
        })?;

        // The 404 body is a different, incompatible JSON shape (a bare
        // string, not an object with `aircraft`) -- checked before any
        // attempt to parse the body as the success type.
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(AircraftMetadataLookupError::NotFound);
        }

        if let Some(err) = map_error_status_metadata(response.status()) {
            return Err(err);
        }

        let parsed: AdsbdbAircraftResponse = response.json().await.map_err(|err| {
            log::warn!("Failed to parse adsbdb aircraft response: {err}");
            AircraftMetadataLookupError::MalformedResponse
        })?;

        normalize_metadata(parsed.response.aircraft)
    }
}

/// Maps a response status to the error the caller should short-circuit on,
/// or `None` for a status this adapter should proceed to parse the body of.
/// The 404 "unknown aircraft" case is handled by its own dedicated check in
/// `lookup_metadata` before this function is ever called -- mirrors
/// `map_error_status` exactly, kept as its own function (rather than shared
/// generically) since it returns a distinct error type (AD-6 discipline).
fn map_error_status_metadata(status: reqwest::StatusCode) -> Option<AircraftMetadataLookupError> {
    if status.is_success() {
        None
    } else {
        Some(AircraftMetadataLookupError::Unavailable)
    }
}

/// Missing/empty `registration` maps to `MalformedResponse` -- every
/// live-verified success response included it, so its absence signals a
/// response that doesn't match the expected shape, not a legitimately
/// incomplete-but-valid record.
fn normalize_metadata(raw: RawAircraft) -> Result<AircraftMetadata, AircraftMetadataLookupError> {
    let registration =
        non_empty(raw.registration).ok_or(AircraftMetadataLookupError::MalformedResponse)?;

    Ok(AircraftMetadata {
        registration,
        type_description: non_empty(raw.type_description),
        icao_type: non_empty(raw.icao_type),
        manufacturer: non_empty(raw.manufacturer),
        registered_owner: non_empty(raw.registered_owner),
        photo_url: non_empty(raw.url_photo),
    })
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

    let (airline_name, airline_iata, airline_icao) = match raw.airline {
        Some(airline) => (
            non_empty(airline.name),
            non_empty(airline.iata),
            non_empty(airline.icao),
        ),
        None => (None, None, None),
    };

    Ok(Route {
        origin_icao,
        origin_iata: non_empty(raw.origin.iata_code),
        origin_name,
        destination_icao,
        destination_iata: non_empty(raw.destination.iata_code),
        destination_name,
        airline_name,
        airline_iata,
        airline_icao,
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
        // `AdsbdbSource` implements two traits that both declare `name()`,
        // so the call must be disambiguated -- both return the same value,
        // since it's the same underlying source for both endpoints.
        assert_eq!(RouteLookup::name(&AdsbdbSource::new()), "adsbdb");
        assert_eq!(AircraftMetadataLookup::name(&AdsbdbSource::new()), "adsbdb");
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
        assert_eq!(route.airline_iata, Some("UA".to_string()));
        assert_eq!(route.airline_icao, Some("UAL".to_string()));
    }

    #[test]
    fn normalize_maps_an_airline_present_with_no_iata_or_icao_code() {
        let raw = RawFlightRoute {
            airline: Some(RawAirline {
                name: Some("Some Airline".to_string()),
                icao: None,
                iata: None,
            }),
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
        let route = normalize(raw).expect("route should still normalize");
        assert_eq!(route.airline_name, Some("Some Airline".to_string()));
        assert_eq!(route.airline_iata, None);
        assert_eq!(route.airline_icao, None);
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
        assert_eq!(route.airline_iata, None);
        assert_eq!(route.airline_icao, None);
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

    #[test]
    fn lookup_metadata_with_empty_icao_hex_returns_not_found_without_any_network_call() {
        let source = AdsbdbSource::new();
        let result = block_on(source.lookup_metadata("   "));
        assert!(matches!(result, Err(AircraftMetadataLookupError::NotFound)));
    }

    #[test]
    fn lookup_metadata_with_a_non_hex_icao_hex_returns_not_found_without_any_network_call() {
        let source = AdsbdbSource::new();
        let result = block_on(source.lookup_metadata("zzzzzz"));
        assert!(matches!(result, Err(AircraftMetadataLookupError::NotFound)));

        let result = block_on(source.lookup_metadata("4c a8 7c"));
        assert!(matches!(result, Err(AircraftMetadataLookupError::NotFound)));
    }

    #[test]
    fn lookup_metadata_with_a_wrong_length_all_hex_icao_hex_returns_not_found_without_any_network_call()
     {
        let source = AdsbdbSource::new();
        // A real mode-S hex is always exactly 6 hex digits -- a 5- or
        // 7-digit all-hex string is still not a real address and must be
        // rejected by the same cheap, no-network-call guard.
        let result = block_on(source.lookup_metadata("4ca87"));
        assert!(matches!(result, Err(AircraftMetadataLookupError::NotFound)));

        let result = block_on(source.lookup_metadata("4ca87cd"));
        assert!(matches!(result, Err(AircraftMetadataLookupError::NotFound)));
    }

    #[test]
    fn map_error_status_metadata_would_misclassify_404_as_unavailable_if_not_intercepted_first() {
        assert!(matches!(
            map_error_status_metadata(reqwest::StatusCode::NOT_FOUND),
            Some(AircraftMetadataLookupError::Unavailable)
        ));
    }

    #[test]
    fn map_error_status_metadata_maps_non_success_to_unavailable() {
        assert!(matches!(
            map_error_status_metadata(reqwest::StatusCode::INTERNAL_SERVER_ERROR),
            Some(AircraftMetadataLookupError::Unavailable)
        ));
        assert!(matches!(
            map_error_status_metadata(reqwest::StatusCode::BAD_GATEWAY),
            Some(AircraftMetadataLookupError::Unavailable)
        ));
    }

    #[test]
    fn map_error_status_metadata_returns_none_for_success() {
        assert!(map_error_status_metadata(reqwest::StatusCode::OK).is_none());
    }

    /// Verified live response for `mode_s=4ca87c`.
    fn aircraft_success_response() -> &'static str {
        r#"{"response":{"aircraft":{"type":"A330 202","icao_type":"A332","manufacturer":"Airbus","mode_s":"4CA87C","registration":"EI-EJG","registered_owner_country_iso_name":"IE","registered_owner_country_name":"Ireland","registered_owner_operator_flag_code":"ITY","registered_owner":"Italia Trasporto Aereo","url_photo":"https://airport-data.com/images/aircraft/001/747/001747494.jpg","url_photo_thumbnail":"https://airport-data.com/images/aircraft/thumbnails/001/747/001747494.jpg"}}}"#
    }

    /// Verified live response for `mode_s=780f34`, with both photo fields `null`.
    fn aircraft_success_response_no_photo() -> &'static str {
        r#"{"response":{"aircraft":{"type":"A320 214SL","icao_type":"A320","manufacturer":"Airbus","mode_s":"780F34","registration":"B-8372","registered_owner_country_iso_name":"CN","registered_owner_country_name":"China","registered_owner_operator_flag_code":"CSC","registered_owner":"Sichuan Airlines","url_photo":null,"url_photo_thumbnail":null}}}"#
    }

    #[test]
    fn normalize_metadata_maps_a_full_record_with_photo_present() {
        let parsed: AdsbdbAircraftResponse = serde_json::from_str(aircraft_success_response())
            .expect("sample response should parse");
        let metadata =
            normalize_metadata(parsed.response.aircraft).expect("full record should normalize");
        assert_eq!(metadata.registration, "EI-EJG");
        assert_eq!(metadata.type_description, Some("A330 202".to_string()));
        assert_eq!(metadata.icao_type, Some("A332".to_string()));
        assert_eq!(metadata.manufacturer, Some("Airbus".to_string()));
        assert_eq!(
            metadata.registered_owner,
            Some("Italia Trasporto Aereo".to_string())
        );
        assert_eq!(
            metadata.photo_url,
            Some("https://airport-data.com/images/aircraft/001/747/001747494.jpg".to_string())
        );
    }

    #[test]
    fn normalize_metadata_maps_a_record_with_no_photo_to_none() {
        let parsed: AdsbdbAircraftResponse =
            serde_json::from_str(aircraft_success_response_no_photo())
                .expect("sample response should parse");
        let metadata =
            normalize_metadata(parsed.response.aircraft).expect("record should still normalize");
        assert_eq!(metadata.registration, "B-8372");
        assert_eq!(metadata.photo_url, None);
    }

    #[test]
    fn normalize_metadata_maps_a_missing_registration_to_malformed_response() {
        let raw = RawAircraft {
            type_description: Some("A330 202".to_string()),
            icao_type: Some("A332".to_string()),
            manufacturer: Some("Airbus".to_string()),
            registration: None,
            registered_owner: Some("Italia Trasporto Aereo".to_string()),
            url_photo: None,
        };
        let result = normalize_metadata(raw);
        assert!(matches!(
            result,
            Err(AircraftMetadataLookupError::MalformedResponse)
        ));
    }

    #[test]
    fn normalize_metadata_maps_a_whitespace_only_registration_to_malformed_response() {
        let raw = RawAircraft {
            type_description: None,
            icao_type: None,
            manufacturer: None,
            registration: Some("   ".to_string()),
            registered_owner: None,
            url_photo: None,
        };
        let result = normalize_metadata(raw);
        assert!(matches!(
            result,
            Err(AircraftMetadataLookupError::MalformedResponse)
        ));
    }
}
