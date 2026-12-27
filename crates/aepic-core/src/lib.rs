//! aepic-core — safe wrappers around the After Effects AEGP API.
//!
//! Responsibilities (per the v0.1.0 design):
//!   * suite acquisition and reference-counted release ([`ae::Ae`])
//!   * `catch_unwind` containment at every FFI boundary ([`ffi`],
//!     [`plugin`])
//!   * RAII undo groups ([`ae::UndoGroup`])
//!   * menu command / panel registration glue ([`plugin`])
//!   * main-thread dispatch so worker threads can reach AE safely
//!     ([`context::AeContext`], [`dispatch`])
//!   * typed AEGP operations (project / comp / layer / property /
//!     keyframe, re-exported at the crate root) on top of
//!     [`context::AeContext`]
//!
//! Threading: raw `Ae` is `!Send`/`!Sync` and only valid on the AE main
//! thread. [`context::AeContext`] is the `Send + Sync` handle plugin code
//! uses from any thread; every call is marshalled onto the main thread
//! through the AEGP idle hook.
//!
//! Low-level boundary: [`ae::Ae`] and [`plugin::PluginState::ae`] expose
//! the raw suite tables for the AE main thread only. They exist for the
//! script bridge and for suite calls the typed API does not cover yet;
//! plugin feature code should prefer the typed API above.

pub mod ae;
pub mod context;
pub mod dispatch;
pub mod error;
pub mod ffi;
#[cfg(feature = "e2e")]
pub mod harness;
pub mod host_settings;
mod mem;
pub mod model;
pub mod plugin;
pub mod script;
pub mod selection;

pub use ae::{Ae, UndoGroup};
pub use context::AeContext;
pub use error::{AeError, Result};
pub use model::layer::LayerId;
pub use model::{
    Comp, Interpolation, Item, ItemKind, Keyframe, LabelId, Layer, Project, Property, StreamValue,
};
pub use plugin::{entry_point, PanelCommand, PanelSpec, PluginContext, PluginState};
pub use script::{execute_script, ScriptContext, ScriptError};
pub use selection::{EditingTarget, LayerSelection, SelectionSubscription};
