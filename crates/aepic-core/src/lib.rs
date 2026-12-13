//! aepic-core — safe wrappers around the After Effects AEGP API.
//!
//! Responsibilities (per the v0.1.0 design):
//!   * suite acquisition and reference-counted release ([`ae::Ae`])
//!   * `catch_unwind` containment at every FFI boundary ([`ffi`],
//!     [`plugin`])
//!   * RAII undo groups ([`ae::UndoGroup`])
//!   * menu command / panel registration glue ([`plugin`])
//!   * AEGP business operations ([`actions`])
//!
//! Threading: all `Ae` methods are FFI calls into After Effects and must
//! run on the AE main thread. `Ae` holds raw pointers and is therefore
//! neither `Send` nor `Sync`.

pub mod actions;
pub mod ae;
#[cfg(feature = "e2e")]
pub mod harness;
pub mod error;
pub mod ffi;
pub mod plugin;
pub mod script;

pub use ae::{Ae, UndoGroup};
pub use error::{AeError, Result};
pub use plugin::{entry_point, PanelSpec, PluginState};
