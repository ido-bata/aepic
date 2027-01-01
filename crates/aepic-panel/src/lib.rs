//! aepic-panel — reusable CPUI-in-AE-panel embedding framework.
//!
//! This crate is a library, not a plugin: generated projects depend on it
//! for [`cpui_host::CpuiHost`] (offscreen CPUI rendering driven by host
//! events) and [`panel_view::install_panel`] (the `NSView` subclass AE's
//! create-panel hook hosts). The plugin entry boilerplate lives in the
//! project template instead, so a generated cdylib never inherits a
//! second set of `EntryPointFunc` exports.
//!
//! The `e2e` feature adds the non-intrusive test boundary
//! ([`harness`] registry + the panel file protocol in `panel_view`);
//! it is never enabled for release plugins.

// The panel embeds an AppKit view, so the whole crate only exists on macOS.
// Off-Apple targets compile to an empty rlib, keeping SDK-independent CI
// (Linux) able to build the workspace.
#[cfg(any(target_os = "macos", test))]
pub mod display;

#[cfg(target_os = "macos")]
pub mod cpui_host;
#[cfg(all(target_os = "macos", feature = "e2e"))]
pub mod harness;
#[cfg(target_os = "macos")]
pub mod host_settings;
#[cfg(target_os = "macos")]
pub mod panel_view;
#[cfg(target_os = "macos")]
mod panel_view_macro;
#[cfg(target_os = "macos")]
mod plugin_macro;
#[cfg(target_os = "macos")]
#[doc(hidden)]
pub mod presentation;
#[cfg(target_os = "macos")]
pub mod ui;

// Re-exported so `plugin!` expansions never require the consuming crate
// to depend on objc2 directly.
#[cfg(target_os = "macos")]
pub use objc2;
#[cfg(target_os = "macos")]
pub use objc2_app_kit;
#[cfg(target_os = "macos")]
pub use objc2_core_foundation;
#[cfg(target_os = "macos")]
pub use objc2_core_graphics;
#[cfg(target_os = "macos")]
pub use objc2_foundation;
#[cfg(target_os = "macos")]
pub use objc2_quartz_core;
