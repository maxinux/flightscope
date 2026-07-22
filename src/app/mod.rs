//! The Aircraft State Manager.
//!
//! Sole writer of aircraft state (architecture AD-2): owns all source-fallback
//! decisions (location, provider failover), publishes the single
//! `DataSourceStatus` value every UI surface reads from, and is the sole writer
//! of config mutations (AD-7). Populated starting in Story 1.2. Stub for Story 1.1.
