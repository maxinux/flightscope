//! Driven adapters implementing the `ports` traits.
//!
//! Each submodule depends on `domain` and `ports` only, never on a sibling
//! adapter (architecture AD-1).

pub mod cache;
pub mod location;
pub mod logos;
pub mod providers;
pub mod route;
