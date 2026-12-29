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
//! build (id + version + executable hash in the ready marker), and the
//! channel itself is granted per launch — `aepic test --e2e` passes a
//! run-scoped `AE_E2E_TRIGGER` path through the environment of the AE
//! instance it owns. Without that variable the protocol is fully
//! inert: no ready marker, no trigger drain, no result writes, so an
//! After Effects instance the run did not launch can never consume,
//! overwrite, or answer another run's channel.

use std::path::PathBuf;
use std::sync::Mutex;

/// `(plugin id, version, build hash)` reported in the ready marker.
static IDENTITY: Mutex<Option<(String, String, String)>> = Mutex::new(None);

/// Binds the protocol to this plugin build. Called once from the
/// plugin's e2e init with the `aepic.toml`-generated identity
/// (`PLUGIN_ID`/`PLUGIN_VERSION`); the build hash fingerprints the
/// loaded executable so `aepic test` can reject stale builds, not just
/// foreign plugins. The channel path is *not* set here — it arrives
/// per launch via `AE_E2E_TRIGGER` (see [`bound_trigger`]).
pub fn identify(plugin_id: &str, version: &str) {
    let build = own_build_hash();
    if let Ok(mut slot) = IDENTITY.lock() {
        *slot = Some((plugin_id.to_string(), version.to_string(), build));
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

/// The run-scoped trigger path granted by `aepic test --e2e` through
/// the `AE_E2E_TRIGGER` environment variable of the AE launch it owns.
/// `None` means this AE instance is not the test target: the protocol
/// stays inert (no ready marker, no drain, no results) so a foreign or
/// user-launched instance can never consume another run's channel.
///
/// Every aepic plugin loaded in the test-launched AE sees the same
/// environment variable, so the path alone does not prove the channel
/// belongs to *this* plugin: the file name must be
/// `<sanitized plugin id>.trigger` (the same name `aepic test`
/// derives). A foreign e2e build stays inert inside the run's AE —
/// it can neither write a ready marker that fails the run nor drain
/// the run's commands.
fn bound_trigger() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("AE_E2E_TRIGGER")?);
    let (id, ..) = IDENTITY.lock().ok().and_then(|slot| slot.clone())?;
    let expected = format!("{}.trigger", aepic_core::harness::sanitize_trigger_id(&id));
    if path.file_name()?.to_str()? != expected {
        return None;
    }
    Some(path)
}

/// Trigger file the harness writes; `None` when this launch was not
/// granted a run channel.
pub fn trigger_path() -> Option<PathBuf> {
    bound_trigger()
}

/// Result file the plugin appends to; `<trigger>.result`.
pub fn result_path() -> Option<PathBuf> {
    let mut p = trigger_path()?.into_os_string();
    p.push(".result");
    Some(PathBuf::from(p))
}

/// Readiness marker; `<trigger>.ready`. The plugin writes
/// `ready <plugin id> <version> <build hash> <host pid>` once the e2e
/// panel is polling, so `aepic test` can wait for AE + plugin load,
/// verify the marker belongs to this exact build, and prove the
/// answering process is the AE instance it launched (the plugin runs
/// in-process, so `std::process::id()` is the host pid).
pub fn ready_path() -> Option<PathBuf> {
    let mut p = trigger_path()?.into_os_string();
    p.push(".ready");
    Some(PathBuf::from(p))
}

/// Marks the protocol ready. Called on every poll tick; writes only
/// while the marker is absent so the file survives trigger clears.
/// No-op without a run binding.
pub fn mark_ready() {
    let Some(path) = ready_path() else {
        return;
    };
    if path.exists() {
        return;
    }
    let (id, version, build) = IDENTITY
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .unwrap_or_else(|| ("unknown".into(), "unknown".into(), "unknown".into()));
    // Write-then-rename so a reader never observes a truncated or
    // half-written marker: `aepic test` parses this file and a partial
    // read must not abort a healthy run. The temp name carries this
    // process's pid so concurrent writers cannot tear each other's
    // temp file; the content is identical either way.
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp_os);
    let content = format!("ready {id} {version} {build} {}\n", std::process::id());
    if std::fs::write(&tmp, content).is_ok() {
        if std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// Reads pending trigger commands and clears the trigger file.
/// Returns `None` when no commands are pending or no run channel is
/// bound.
pub fn take_commands() -> Option<Vec<String>> {
    let path = trigger_path()?;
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

/// Appends one result line for a command. No-op without a run
/// binding.
pub fn append_result(line: &str) {
    use std::io::Write;
    let Some(path) = result_path() else {
        return;
    };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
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
    if trigger_path().is_none() {
        return;
    }
    mark_ready();
}

/// One protocol poll cycle on the AEGP idle hook: mark ready, drain the
/// trigger file, execute each command through the registered executor,
/// append the results. Commands are left in place while no executor is
/// installed so an early poll cannot swallow them.
pub fn poll() {
    if trigger_path().is_none() {
        return;
    }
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

#[cfg(test)]
fn reset_identity() {
    if let Ok(mut slot) = IDENTITY.lock() {
        *slot = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serializes tests that mutate `AE_E2E_TRIGGER` — cargo runs test
    /// threads in parallel and env is process-global.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn unbound_protocol_is_inert() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::remove_var("AE_E2E_TRIGGER");
        // Without a run binding there is no channel at all: nothing to
        // poll, drain, mark, or append — an AE instance the test run
        // did not launch can never touch another run's protocol.
        assert!(trigger_path().is_none());
        assert!(result_path().is_none());
        assert!(ready_path().is_none());
        assert!(take_commands().is_none());
        mark_ready();
        append_result("ok");
        poll_ready();
        poll();
    }

    #[test]
    fn bound_trigger_comes_from_env() {
        let _guard = ENV_LOCK.lock().unwrap();
        identify("com.example.test", "0.0.0");
        let dir = std::env::temp_dir().join(format!("aepic-harness-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let trigger = dir.join("com.example.test.trigger");
        std::env::set_var("AE_E2E_TRIGGER", &trigger);

        assert_eq!(trigger_path(), Some(trigger.clone()));
        let mut expected_result = trigger.clone().into_os_string();
        expected_result.push(".result");
        assert_eq!(result_path(), Some(PathBuf::from(expected_result)));
        let mut expected_ready = trigger.clone().into_os_string();
        expected_ready.push(".ready");
        assert_eq!(ready_path(), Some(PathBuf::from(expected_ready)));

        // The ready marker carries plugin identity and the host pid —
        // the CLI uses the pid to prove the answering process is the
        // AE instance it launched.
        mark_ready();
        let content = std::fs::read_to_string(ready_path().unwrap()).unwrap();
        let fields: Vec<&str> = content.split_whitespace().collect();
        assert_eq!(fields[0], "ready");
        assert_eq!(fields.len(), 5, "{content}");
        assert_eq!(fields[4], std::process::id().to_string());

        // Commands round-trip through the bound channel.
        std::fs::write(&trigger, "invoke ping\n").unwrap();
        assert_eq!(take_commands(), Some(vec!["invoke ping".to_string()]));
        assert!(!trigger.exists(), "trigger file must be consumed");

        std::env::remove_var("AE_E2E_TRIGGER");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn foreign_trigger_name_stays_inert() {
        let _guard = ENV_LOCK.lock().unwrap();
        identify("com.example.test", "0.0.0");
        let dir =
            std::env::temp_dir().join(format!("aepic-harness-foreign-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Another plugin's run channel: the env var is process-global,
        // so every aepic plugin in the test-launched AE sees it. Only
        // the plugin whose id matches the trigger file name may bind.
        let foreign = dir.join("com.example.other.trigger");
        std::env::set_var("AE_E2E_TRIGGER", &foreign);
        assert!(trigger_path().is_none());
        assert!(ready_path().is_none());
        mark_ready();
        assert!(!dir.join("com.example.other.trigger.ready").exists());

        // Same plugin id with characters the CLI sanitizes still binds.
        identify("com.example.weird id", "0.0.0");
        let own = dir.join("com.example.weird_id.trigger");
        std::env::set_var("AE_E2E_TRIGGER", &own);
        assert_eq!(trigger_path(), Some(own));

        std::env::remove_var("AE_E2E_TRIGGER");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn env_without_identity_stays_inert() {
        let _guard = ENV_LOCK.lock().unwrap();
        reset_identity();
        let dir = std::env::temp_dir().join(format!("aepic-harness-noid-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Env present but `identify` never ran (foreign build, or a
        // poll before panel init): the channel must stay unbound.
        let trigger = dir.join("com.example.test.trigger");
        std::env::set_var("AE_E2E_TRIGGER", &trigger);
        assert!(trigger_path().is_none());
        assert!(ready_path().is_none());
        mark_ready();
        assert!(!dir.join("com.example.test.trigger.ready").exists());
        std::env::remove_var("AE_E2E_TRIGGER");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
