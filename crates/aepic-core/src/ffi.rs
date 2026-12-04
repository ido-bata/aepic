//! FFI-boundary helpers: panic containment and diagnostic logging.

use std::ffi::CString;

/// Write a diagnostic line where it can be recovered during real-AE runs.
///
/// `AEGP_WriteToOSConsole` is the AE-sanctioned channel, but it lives
/// deeper in `AEGP_UtilitySuite6` than the shim currently declares; stderr
/// is captured by `ae-a8n`-style runners and Console.app, so it is the
/// Spike-A channel. Structured logging arrives with Spike C.
pub fn log_line(message: &str) {
    eprintln!("{message}");
}

/// Log an error value without panicking.
pub fn log_error(context: &str, err: &dyn std::fmt::Display) {
    eprintln!("aepic: {context}: {err}");
}

/// NUL-terminated CString for AE string params; interior NUL is an error.
pub fn z(text: &str) -> Result<CString, crate::error::AeError> {
    CString::new(text).map_err(|_| crate::error::AeError::local("string contains NUL"))
}
