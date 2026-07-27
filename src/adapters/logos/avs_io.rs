//! `LogoLookup` implementation talking to `pics.avs.io`'s free,
//! unauthenticated airline-logo image endpoint (Story 8.1).
//!
//! Endpoint shape verified live during this story's creation via real
//! `curl` calls -- see the story file's Dev Notes for the exact evidence
//! (real 96x96 PNGs for `UA`/`DL`/`AA`; a syntactically-valid-but-unknown
//! 2-letter code like `ZZ` still returns HTTP 200 with a different, smaller
//! PNG -- almost certainly a generic "no logo" placeholder, not a 404).
//! This adapter therefore has no reliable way to distinguish "real logo"
//! from "placeholder for an unrecognized code" from the HTTP response
//! alone, and doesn't try to -- any 200 response with valid PNG bytes is
//! returned as-is; only transport failures and non-image responses are
//! errors.

use std::time::Duration;

use crate::ports::{LogoLookup, LogoLookupError};

const BASE_URL: &str = "https://pics.avs.io";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

/// Fetches at the same resolution `ui/fids.rs` displays it at
/// (`.max_size(egui::vec2(200.0, 200.0))`) -- the endpoint's path segments
/// encode width/height directly (verified live: `/200/200/{code}.png` also
/// returns a real PNG, ~8KB), so this and the display size are kept in sync
/// deliberately, same "fetch at display resolution" reasoning as the
/// original 96px review patch this one supersedes (the FIDS board now
/// fills the whole panel rather than a small card, so the logo needed to
/// scale up with it).
const LOGO_SIZE_PX: u32 = 200;

/// Review patch: a cap on the response body before it's fully buffered into
/// memory -- this is a free, unauthenticated third-party endpoint with no
/// documented size guarantee; a real airline logo at this resolution is a
/// few KB (verified live), so 1 MiB is generous headroom while still
/// bounding an unexpectedly large or misbehaving response.
const MAX_LOGO_BYTES: u64 = 1_000_000;

/// The first 8 bytes every valid PNG file starts with -- used as a cheap
/// sanity check that the response body is actually image data, not (e.g.)
/// an HTML error page served with a misleading `200` status.
const PNG_MAGIC: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

pub struct AvsIoSource {
    client: reqwest::Client,
}

impl AvsIoSource {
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

impl Default for AvsIoSource {
    fn default() -> Self {
        Self::new()
    }
}

/// Review patch: extracted so the HTTP-status-to-error mapping has a direct
/// unit test independent of the network, the same "extract for testability"
/// precedent `adapters/route/adsbdb.rs`'s own `map_error_status` already
/// establishes for this exact kind of check. `None` means "proceed" (a
/// success status); `Some(err)` means fail with `err`.
fn map_status(status: reqwest::StatusCode) -> Option<LogoLookupError> {
    if status.is_success() {
        None
    } else {
        Some(LogoLookupError::Unavailable)
    }
}

/// Review patch: extracted so the PNG-signature validation has a direct
/// unit test independent of the network -- same reasoning as `map_status`.
fn is_valid_png(bytes: &[u8]) -> bool {
    bytes.len() >= PNG_MAGIC.len() && bytes[..PNG_MAGIC.len()] == PNG_MAGIC
}

impl LogoLookup for AvsIoSource {
    fn name(&self) -> &'static str {
        "avs_io"
    }

    async fn lookup_logo(&self, airline_iata: &str) -> Result<Vec<u8>, LogoLookupError> {
        let trimmed = airline_iata.trim();
        // A real IATA airline code is alphanumeric (2 letters, occasionally
        // digit-containing for some carriers); anything else -- including
        // characters that would otherwise be spliced unencoded into the
        // request URL below -- can't be a code we'd ever get a real logo
        // for, so it's rejected the same cheap, no-network-call way
        // `lookup_route`'s empty/non-alphanumeric callsign guard already is.
        if trimmed.is_empty() || !trimmed.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(LogoLookupError::NotFound);
        }

        let url = format!("{BASE_URL}/{LOGO_SIZE_PX}/{LOGO_SIZE_PX}/{trimmed}.png");

        let response = self.client.get(&url).send().await.map_err(|err| {
            log::warn!("avs.io logo request failed: {err}");
            LogoLookupError::Unavailable
        })?;

        if let Some(err) = map_status(response.status()) {
            return Err(err);
        }

        // Review patch: reject upfront when the server discloses a size
        // that already exceeds the cap, before spending any time/memory
        // reading the body at all. Not every response carries
        // `Content-Length`, so this is a fast-path check, not the only one.
        if response
            .content_length()
            .is_some_and(|len| len > MAX_LOGO_BYTES)
        {
            log::warn!("avs.io logo response for {trimmed:?} exceeded the size cap, rejecting");
            return Err(LogoLookupError::MalformedResponse);
        }

        let bytes = response.bytes().await.map_err(|err| {
            log::warn!("Failed to read avs.io logo response body: {err}");
            LogoLookupError::MalformedResponse
        })?;

        if bytes.len() as u64 > MAX_LOGO_BYTES {
            log::warn!("avs.io logo response for {trimmed:?} exceeded the size cap, rejecting");
            return Err(LogoLookupError::MalformedResponse);
        }

        if !is_valid_png(&bytes) {
            return Err(LogoLookupError::MalformedResponse);
        }

        Ok(bytes.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_is_avs_io() {
        assert_eq!(LogoLookup::name(&AvsIoSource::new()), "avs_io");
    }

    #[tokio::test]
    async fn lookup_logo_with_an_empty_iata_code_returns_not_found_without_any_network_call() {
        let source = AvsIoSource::new();
        let result = source.lookup_logo("").await;
        assert!(matches!(result, Err(LogoLookupError::NotFound)));
    }

    #[tokio::test]
    async fn lookup_logo_with_a_non_alphanumeric_iata_code_returns_not_found_without_any_network_call()
     {
        let source = AvsIoSource::new();
        let result = source.lookup_logo("U/A").await;
        assert!(matches!(result, Err(LogoLookupError::NotFound)));
    }

    #[test]
    fn png_magic_matches_a_real_png_header() {
        // A minimal real PNG signature (not a full valid image, just the
        // 8-byte magic every PNG file starts with) -- proves the constant
        // itself is correct without needing network access in this test.
        let real_png_header: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        assert_eq!(PNG_MAGIC, real_png_header);
    }

    #[test]
    fn map_status_treats_success_codes_as_no_error() {
        assert!(map_status(reqwest::StatusCode::OK).is_none());
    }

    #[test]
    fn map_status_maps_non_success_to_unavailable() {
        assert!(matches!(
            map_status(reqwest::StatusCode::NOT_FOUND),
            Some(LogoLookupError::Unavailable)
        ));
        assert!(matches!(
            map_status(reqwest::StatusCode::INTERNAL_SERVER_ERROR),
            Some(LogoLookupError::Unavailable)
        ));
    }

    #[test]
    fn is_valid_png_accepts_real_png_magic_bytes() {
        let mut bytes = PNG_MAGIC.to_vec();
        bytes.extend_from_slice(&[0, 0, 0, 0]); // trailing content doesn't matter
        assert!(is_valid_png(&bytes));
    }

    #[test]
    fn is_valid_png_rejects_an_html_error_page_served_with_a_200_status() {
        // Exactly the failure mode `is_valid_png` exists to catch: a
        // misconfigured endpoint or proxy serving an HTML error body
        // alongside a success status.
        let html = b"<!DOCTYPE html><html><body>Not Found</body></html>";
        assert!(!is_valid_png(html));
    }

    #[test]
    fn is_valid_png_rejects_a_body_shorter_than_the_magic_itself() {
        assert!(!is_valid_png(&PNG_MAGIC[..4]));
    }

    #[test]
    fn is_valid_png_rejects_an_empty_body() {
        assert!(!is_valid_png(&[]));
    }
}
