//! FFI-boundary helpers: panic containment and diagnostic logging.

use std::ffi::CString;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

/// Diagnostics mirror AE's main-thread stderr — the channel `ae-a8n`-style
/// runners capture — and append to a temp file, because a GUI-launched
/// After Effects has no recoverable stderr. The design doc (§8 Spike C)
/// formalizes structured output; plain lines are the Spike-A contract.
///
/// The file lives in the process temp dir (`DARWIN_USER_TEMP_DIR` on
/// macOS); resolve it with `getconf DARWIN_USER_TEMP_DIR`. The E2E runner
/// clears it before launching AE so a run only sees its own lines.
fn log_file() -> std::path::PathBuf {
    std::env::temp_dir().join("aepic-plugin.log")
}

static LOG_FILE_FAILED: AtomicBool = AtomicBool::new(false);

fn append_log(message: &str) {
    // Append failures are swallowed after the first: logging must never
    // break plugin execution, and retrying a missing dir every call is
    // worse than losing diagnostics.
    if LOG_FILE_FAILED.load(Ordering::Relaxed) {
        return;
    }
    match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file())
    {
        Ok(mut f) => {
            let _ = writeln!(f, "{message}");
        }
        Err(_) => {
            LOG_FILE_FAILED.store(true, Ordering::Relaxed);
        }
    }
}

/// Write a diagnostic line to stderr and the temp log file.
pub fn log_line(message: &str) {
    eprintln!("{message}");
    append_log(message);
}

/// Log an error value without panicking.
pub fn log_error(context: &str, err: &dyn std::fmt::Display) {
    log_line(&format!("aepic: {context}: {err}"));
}

/// NUL-terminated CString for AE string params; interior NUL is an error.
pub fn z(text: &str) -> Result<CString, crate::error::AeError> {
    CString::new(text).map_err(|_| crate::error::AeError::local("string contains NUL"))
}
