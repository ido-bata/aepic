//! Test-boundary file protocol (feature `e2e` only — never compiled into release
//! plugins).
//!
//! The test harness writes one command per line to the trigger file and
//! reads one result line per command from `<trigger>.result`:
//!
//! ```text
//! click <x> <y>          # primary-button click at logical panel coords
//! key <name> [mods] [text]  # e.g. `key z cmd`, `key enter`
//! state                  # plugin state JSON (aepic_core::e2e provider)
//! invoke <name> [json]   # named plugin invoker with JSON args
//! ```
//!
//! Result lines are `ok <payload>` or `err <message>`; `state`/`invoke`
//! payloads are compact single-line JSON.

use std::path::PathBuf;

/// Trigger file the harness writes; override with `AE_E2E_TRIGGER`.
pub fn trigger_path() -> PathBuf {
    if let Some(path) = std::env::var_os("AE_E2E_TRIGGER") {
        return PathBuf::from(path);
    }
    let tmp = std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into());
    PathBuf::from(tmp).join("aepic-e2e.trigger")
}

/// Result file the plugin appends to; `<trigger>.result`.
pub fn result_path() -> PathBuf {
    let mut p = trigger_path().into_os_string();
    p.push(".result");
    PathBuf::from(p)
}

/// Readiness marker; `<trigger>.ready`. The plugin touches it once the
/// e2e panel is polling, so `aepic test` can wait for AE + plugin load
/// instead of timing out on a still-launching or dialog-blocked AE.
pub fn ready_path() -> PathBuf {
    let mut p = trigger_path().into_os_string();
    p.push(".ready");
    PathBuf::from(p)
}

/// Marks the protocol ready. Called on every poll tick; writes only
/// while the marker is absent so the file survives trigger clears.
pub fn mark_ready() {
    let path = ready_path();
    if !path.exists() {
        let _ = std::fs::write(&path, b"ready\n");
    }
}

/// Reads pending trigger commands and clears the trigger file.
/// Returns `None` when no commands are pending.
pub fn take_commands() -> Option<Vec<String>> {
    let path = trigger_path();
    let text = std::fs::read_to_string(&path).ok()?;
    if text.trim().is_empty() {
        return None;
    }
    let _ = std::fs::remove_file(&path);
    Some(
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_string)
            .collect(),
    )
}

/// Appends one result line for a command.
pub fn append_result(line: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(result_path())
    {
        let _ = writeln!(f, "{line}");
    }
}
