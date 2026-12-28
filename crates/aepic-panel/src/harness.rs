//! Test-boundary file protocol (feature `e2e` only — never compiled into release
//! plugins).
//!
//! The test harness writes one command per line to the trigger file and
//! reads one result line per command from `<trigger>.result`:
//!
//! ```text
//! click <x> <y>          # primary-button click at logical panel coords
//! scroll <x> <y> <dx> <dy>  # pixel-precise scroll with pointer at x,y
//! key <name> [mods] [text]  # e.g. `key z cmd`, `key enter`
//! key_os <name> [mods]   # OS-level CGEvent; reaches menu equivalents
//! state                  # plugin state JSON (aepic_core::e2e provider)
//! invoke <name> [json]   # named plugin invoker with JSON args
//! ```
//!
//! Result lines are `ok <payload>` or `err <message>`; `state`/`invoke`
//! payloads are compact single-line JSON.
//!
//! Target isolation: [`identify`] binds the protocol to one plugin
//! build — the trigger path becomes per-plugin
//! (`$TMPDIR/aepic-e2e-<id>.trigger`) and the ready marker carries the
//! plugin id + version so `aepic test` can reject stale markers and
//! foreign plugins instead of passing against the wrong target.

use std::path::PathBuf;
use std::sync::Mutex;

/// Trigger file the harness writes; override with `AE_E2E_TRIGGER`.
static TRIGGER_OVERRIDE: Mutex<Option<PathBuf>> = Mutex::new(None);
/// `(plugin id, version, build hash)` reported in the ready marker.
static IDENTITY: Mutex<Option<(String, String, String)>> = Mutex::new(None);

/// Binds the protocol to this plugin build. Called once from the
/// plugin's e2e init with the `aepic.toml`-generated identity
/// (`PLUGIN_ID`/`PLUGIN_VERSION`); the build hash fingerprints the
/// loaded executable so `aepic test` can reject stale builds, not just
/// foreign plugins.
pub fn identify(plugin_id: &str, version: &str) {
    let build = own_build_hash();
    if let Ok(mut slot) = IDENTITY.lock() {
        *slot = Some((plugin_id.to_string(), version.to_string(), build));
    }
    if let Ok(mut slot) = TRIGGER_OVERRIDE.lock() {
        *slot = Some(session_trigger_path(plugin_id));
    }
}

/// FNV-1a fingerprint of the Mach-O this code is loaded from — the
/// installed bundle executable, resolved via `dladdr` on a local
/// symbol (the process exe is AE itself, not the plugin).
fn own_build_hash() -> String {
    own_exe_path()
        .and_then(|p| std::fs::read(p).ok())
        .map(|bytes| format!("{:016x}", aepic_core::harness::fnv1a64(&bytes)))
        .unwrap_or_else(|| "unknown".into())
}

#[cfg(target_os = "macos")]
fn own_exe_path() -> Option<PathBuf> {
    use std::ffi::CStr;
    use std::os::raw::{c_char, c_int, c_void};

    #[repr(C)]
    struct DlInfo {
        dli_fname: *const c_char,
        dli_fbase: *mut c_void,
        dli_sname: *const c_char,
        dli_saddr: *const c_void,
    }
    extern "C" {
        fn dladdr(addr: *const c_void, info: *mut DlInfo) -> c_int;
    }

    let mut info: DlInfo = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a valid out-pointer; the address is inside this
    // crate's image for the duration of the call.
    let rc = unsafe { dladdr(own_build_hash as *const c_void, &mut info) };
    if rc == 0 || info.dli_fname.is_null() {
        return None;
    }
    // SAFETY: dladdr guarantees dli_fname is a valid C string.
    let path = unsafe { CStr::from_ptr(info.dli_fname) }.to_str().ok()?;
    Some(PathBuf::from(path))
}

#[cfg(not(target_os = "macos"))]
fn own_exe_path() -> Option<PathBuf> {
    None
}

/// `$TMPDIR/aepic-e2e-<sanitized id>.trigger` — one protocol channel per
/// plugin id so two e2e plugins (or a stale foreign build) cannot
/// cross-talk. Must match `aepic-cli`'s `test.rs` derivation.
pub fn session_trigger_path(plugin_id: &str) -> PathBuf {
    let tmp = std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into());
    PathBuf::from(tmp).join(format!("aepic-e2e-{}.trigger", sanitize_id(plugin_id)))
}

/// Keeps path-safe characters; everything else becomes `_`.
fn sanitize_id(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Trigger file the harness writes; override with `AE_E2E_TRIGGER`.
pub fn trigger_path() -> PathBuf {
    if let Some(path) = std::env::var_os("AE_E2E_TRIGGER") {
        return PathBuf::from(path);
    }
    if let Ok(slot) = TRIGGER_OVERRIDE.lock() {
        if let Some(path) = slot.as_ref() {
            return path.clone();
        }
    }
    // Unidentified plugin (framework used without `identify`): shared
    // legacy path. `aepic test` always expects an identified plugin, so
    // this only serves ad-hoc/manual protocol use.
    let tmp = std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into());
    PathBuf::from(tmp).join("aepic-e2e.trigger")
}

/// Result file the plugin appends to; `<trigger>.result`.
pub fn result_path() -> PathBuf {
    let mut p = trigger_path().into_os_string();
    p.push(".result");
    PathBuf::from(p)
}

/// Readiness marker; `<trigger>.ready`. The plugin writes
/// `ready <plugin id> <version> <build hash>` once the e2e panel is
/// polling, so `aepic test` can wait for AE + plugin load *and* verify
/// the marker belongs to this exact build of the project under test.
pub fn ready_path() -> PathBuf {
    let mut p = trigger_path().into_os_string();
    p.push(".ready");
    PathBuf::from(p)
}

/// Marks the protocol ready. Called on every poll tick; writes only
/// while the marker is absent so the file survives trigger clears.
pub fn mark_ready() {
    let path = ready_path();
    if path.exists() {
        return;
    }
    let (id, version, build) = IDENTITY
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .unwrap_or_else(|| ("unknown".into(), "unknown".into(), "unknown".into()));
    let _ = std::fs::write(&path, format!("ready {id} {version} {build}\n"));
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

thread_local! {
    /// Command executor installed by the panel view; runs on the AE main
    /// thread only, so no `Send` bound is needed.
    static EXECUTOR: std::cell::RefCell<Option<Box<dyn Fn(&str) -> String>>> =
        const { std::cell::RefCell::new(None) };
}

/// Serializes protocol drains; only [`poll`] takes it, but the guard
/// keeps a future second AEGP-context caller from interleaving.
static POLL_LOCK: Mutex<()> = Mutex::new(());

/// Installs the command executor (the panel view) used by [`poll`].
pub fn set_executor(exec: Box<dyn Fn(&str) -> String>) {
    EXECUTOR.with(|slot| *slot.borrow_mut() = Some(exec));
}

/// Timer-side poll: publishes the ready marker only. Command execution
/// is reserved for [`poll`], which runs inside the AEGP idle-hook
/// callback — the one context where AEGP project/item access is legal.
/// Draining commands from an `NSTimer` instead fails intermittently with
/// "no project is open" whenever the timer wins the race against the
/// idle hook.
pub fn poll_ready() {
    mark_ready();
}

/// One protocol poll cycle on the AEGP idle hook: mark ready, drain the
/// trigger file, execute each command through the registered executor,
/// append the results. Commands are left in place while no executor is
/// installed so an early poll cannot swallow them.
pub fn poll() {
    let _guard = POLL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    mark_ready();
    let has_executor = EXECUTOR.with(|slot| slot.borrow().is_some());
    if !has_executor {
        return;
    }
    let Some(commands) = take_commands() else {
        return;
    };
    EXECUTOR.with(|slot| {
        if let Some(exec) = slot.borrow().as_ref() {
            for command in &commands {
                // `poll` is reached from an `extern "C"` callback; a
                // plugin panic must not unwind into AE.
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| exec(command)))
                        .unwrap_or_else(|_| "err panic in e2e command executor".to_string());
                append_result(&result);
            }
        }
    });
}
