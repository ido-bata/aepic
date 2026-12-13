//! aepic-sys — FFI bindings to the local Adobe After Effects SDK.
//!
//! Bindings are generated at build time by `build.rs`:
//!   * AE SDK resolvable  -> bindgen over the real SDK headers.
//!   * AE SDK absent      -> bindgen over the committed `shim.h`, which
//!     declares only the FFI surface aepic consumes. SDK-less builds stay
//!     green for CI/contributors; nothing produced this way is ever loaded
//!     into After Effects.
//!
//! The Adobe SDK is never bundled (ADR-0001/0003). See `sdk_resolve` for
//! the resolution contract shared with `aepic doctor`.

// The generated bindings preserve C naming; relax lints for that surface.
#![allow(non_camel_case_types)]
#![allow(non_upper_case_globals)]
#![allow(non_snake_case)]
#![allow(dead_code)]
#![allow(clippy::all)]

pub mod sdk_resolve;

include!(concat!(env!("OUT_DIR"), "/bindings.rs"));

/// Whether bindings were generated from the real AE SDK (vs `shim.h`).
#[cfg(aepic_sdk_present)]
pub const SDK_PRESENT: bool = true;
/// Whether bindings were generated from the real AE SDK (vs `shim.h`).
#[cfg(not(aepic_sdk_present))]
pub const SDK_PRESENT: bool = false;
