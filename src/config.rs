//! Typed `Config`, parsed once from TOML at startup (architecture AD-7).
//!
//! No component re-reads the raw config file after startup; mutation flows
//! through `app` as sole writer. Populated starting in Story 1.2. Stub for
//! Story 1.1.
