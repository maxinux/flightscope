//! `LogoLookup` implementation for aircraft *manufacturer* logos (as
//! opposed to `avs_io`'s airline logos), used by `ui/fids.rs` as a fallback
//! for aircraft with no resolved commercial route/airline -- i.e. private/
//! general-aviation traffic (the FIDS board's own "when it is private" case).
//!
//! Unlike `avs_io`, there is no known free, unauthenticated, manufacturer-
//! name-keyed logo API (manufacturer names are far less standardized than
//! 2-letter IATA airline codes, and no equivalent to `pics.avs.io` was found
//! for this). Instead this adapter reads static PNG files from
//! `assets/manufacturer-logos/{key}.png` in the repo -- deliberately
//! *gitignored* (manufacturer logos/brand marks aren't this project's to
//! redistribute) and populated locally by running
//! `scripts/fetch-manufacturer-logos.sh`, which documents its own source and
//! the exact manufacturer -> key mapping this adapter expects. A fresh clone
//! with no script run simply resolves nothing here -- the FIDS board falls
//! back to text-only rendering, same as an unresolved airline logo already
//! does.
use std::path::PathBuf;

use crate::ports::{LogoLookup, LogoLookupError};

/// The first 8 bytes every valid PNG file starts with -- same sanity check
/// `adapters/logos/avs_io.rs` uses, duplicated rather than shared since the
/// two adapters have no other reason to depend on each other.
const PNG_MAGIC: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

fn is_valid_png(bytes: &[u8]) -> bool {
    bytes.len() >= PNG_MAGIC.len() && bytes[..PNG_MAGIC.len()] == PNG_MAGIC
}

/// Normalizes a raw manufacturer string (e.g. `adsbdb.com`'s
/// `AircraftMetadata.manufacturer`, typically already a clean brand name
/// like `"Cessna"` or `"Airbus"`) into the lowercase, dash-separated key
/// `scripts/fetch-manufacturer-logos.sh` names its downloaded files with --
/// e.g. `"Cessna"` -> `"cessna"`, `"Cirrus Design Corp"` ->
/// `"cirrus-design-corp"`. A manufacturer string with a different level of
/// detail than the script's own hardcoded key list (e.g. a longer legal
/// entity name where the script only fetched the short brand name) simply
/// won't match any file on disk -- a known, disclosed limitation (see this
/// module's own doc comment), not a bug this function tries to solve.
pub(crate) fn manufacturer_logo_key(manufacturer: &str) -> String {
    let mut key = String::with_capacity(manufacturer.len());
    let mut last_was_dash = true; // suppresses a leading dash
    for ch in manufacturer.chars() {
        if ch.is_ascii_alphanumeric() {
            key.push(ch.to_ascii_lowercase());
            last_was_dash = false;
        } else if !last_was_dash {
            key.push('-');
            last_was_dash = true;
        }
    }
    if key.ends_with('-') {
        key.pop();
    }
    key
}

fn assets_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/manufacturer-logos")
}

pub struct StaticManufacturerLogoSource;

impl StaticManufacturerLogoSource {
    pub fn new() -> Self {
        Self
    }
}

impl Default for StaticManufacturerLogoSource {
    fn default() -> Self {
        Self::new()
    }
}

impl LogoLookup for StaticManufacturerLogoSource {
    fn name(&self) -> &'static str {
        "manufacturer_static"
    }

    async fn lookup_logo(&self, manufacturer: &str) -> Result<Vec<u8>, LogoLookupError> {
        let key = manufacturer_logo_key(manufacturer);
        if key.is_empty() {
            return Err(LogoLookupError::NotFound);
        }

        let path = assets_dir().join(format!("{key}.png"));
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(LogoLookupError::NotFound);
            }
            Err(err) => {
                log::warn!("Failed to read manufacturer logo file {path:?}: {err}");
                return Err(LogoLookupError::Unavailable);
            }
        };

        if !is_valid_png(&bytes) {
            return Err(LogoLookupError::MalformedResponse);
        }

        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_is_manufacturer_static() {
        assert_eq!(
            LogoLookup::name(&StaticManufacturerLogoSource::new()),
            "manufacturer_static"
        );
    }

    #[test]
    fn manufacturer_logo_key_lowercases_a_simple_brand_name() {
        assert_eq!(manufacturer_logo_key("Cessna"), "cessna");
    }

    #[test]
    fn manufacturer_logo_key_collapses_internal_whitespace_and_punctuation_to_single_dashes() {
        assert_eq!(
            manufacturer_logo_key("Cirrus  Design, Corp."),
            "cirrus-design-corp"
        );
    }

    #[test]
    fn manufacturer_logo_key_strips_a_trailing_separator() {
        assert_eq!(manufacturer_logo_key("Boeing ("), "boeing");
    }

    #[test]
    fn manufacturer_logo_key_of_an_empty_string_is_empty() {
        assert_eq!(manufacturer_logo_key(""), "");
    }

    #[tokio::test]
    async fn lookup_logo_for_an_unknown_manufacturer_returns_not_found_without_a_malformed_response()
     {
        let source = StaticManufacturerLogoSource::new();
        let result = source
            .lookup_logo("Definitely Not A Real Manufacturer Xyzzy")
            .await;
        assert!(matches!(result, Err(LogoLookupError::NotFound)));
    }

    #[tokio::test]
    async fn lookup_logo_for_an_empty_manufacturer_returns_not_found() {
        let source = StaticManufacturerLogoSource::new();
        let result = source.lookup_logo("").await;
        assert!(matches!(result, Err(LogoLookupError::NotFound)));
    }

    #[test]
    fn is_valid_png_accepts_real_png_magic_bytes() {
        let mut bytes = PNG_MAGIC.to_vec();
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        assert!(is_valid_png(&bytes));
    }

    #[test]
    fn is_valid_png_rejects_a_body_shorter_than_the_magic_itself() {
        assert!(!is_valid_png(&PNG_MAGIC[..4]));
    }
}
