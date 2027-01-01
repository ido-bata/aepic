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
//! key_text <name> [mods] [text]  # focused text input only; never forwards
//! key_os <name> [mods]   # OS-level CGEvent; reaches menu equivalents
//! state                  # plugin state JSON (aepic_core::e2e provider)
//! invoke <name> [json]   # named plugin invoker with JSON args
//! ```
//!
//! Result lines are `ok <payload>` or `err <message>`; `state`/`invoke`
//! payloads are compact single-line JSON.
//!
//! `aepic test --e2e` passes a run-scoped trigger path to AE via
//! `AE_E2E_TRIGGER_V3_<build>_<hex UTF-8 plugin id>`. The panel uses
//! [`identify`] to select its own binding and checks the CLI's `.owner`
//! record against its current audit token. Without both, the protocol
//! is inert (no ready marker, trigger drain, or result writes).

use std::path::PathBuf;
use std::sync::Mutex;

use aepic_core::harness::host_binding;

/// `(plugin id, version, build hash)` reported in the ready marker.
static IDENTITY: Mutex<Option<(String, String, String)>> = Mutex::new(None);

/// Binds the protocol to this plugin build. Called once from the
/// plugin's e2e init with the `aepic.toml`-generated identity
/// (`PLUGIN_ID`/`PLUGIN_VERSION`); the build hash fingerprints the
/// loaded executable so `aepic test` can reject stale builds, not just
/// foreign plugins. The channel path is *not* set here — it arrives
/// per launch via the identity-scoped environment (see [`bound_trigger`]).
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

/// The run-scoped trigger bound to this plugin ID, build, and host generation.
/// The filename must also be `<sanitized plugin id>.trigger`, but it
/// cannot disambiguate IDs that sanitize to the same name.
fn bound_trigger() -> Option<PathBuf> {
    let (id, _, build) = IDENTITY.lock().ok()?.clone()?;
    let key = aepic_core::harness::trigger_env_key(&id, &build);
    let path = PathBuf::from(std::env::var_os(&key)?);
    let expected = format!("{}.trigger", aepic_core::harness::sanitize_trigger_id(&id));
    if path.file_name()?.to_str()? != expected {
        return None;
    }
    host_binding::permits(&path, &key, host_binding::current_token()?).then_some(path)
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

/// Takes complete trigger commands only after removing their file.
pub fn take_commands() -> Option<Vec<String>> {
    let path = trigger_path()?;
    let text = std::fs::read_to_string(&path).ok()?;
    if !text.ends_with('\n') || text.trim().is_empty() {
        return None;
    }
    std::fs::remove_file(&path).ok()?;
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

/// Checks an E2E protocol command on the AEGP idle hook before dispatch.
/// An error is returned to the runner and the executor is not called.
pub type CommandGuard = fn(&str) -> Result<(), String>;

static COMMAND_GUARD: Mutex<Option<CommandGuard>> = Mutex::new(None);

/// Installs the guard used by [`poll`]. Without one, commands dispatch normally.
pub fn set_command_guard(guard: CommandGuard) {
    *COMMAND_GUARD.lock().unwrap_or_else(|e| e.into_inner()) = Some(guard);
}

fn dispatch(
    line: &str,
    guard: Option<CommandGuard>,
    authorized: impl FnOnce() -> bool,
    exec: &dyn Fn(&str) -> String,
) -> Option<String> {
    if let Some(guard) = guard {
        if let Err(e) = guard(line) {
            return Some(format!("err {e}"));
        }
    }
    authorized().then(|| exec(line))
}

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
                if trigger_path().is_none() {
                    break;
                }
                // `poll` is reached from an `extern "C"` callback; a
                // plugin panic must not unwind into AE.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let guard = *COMMAND_GUARD.lock().unwrap_or_else(|e| e.into_inner());
                    dispatch(command, guard, || trigger_path().is_some(), exec.as_ref())
                }))
                .unwrap_or_else(|_| Some("err panic in e2e command executor".to_string()));
                let Some(result) = result else { break };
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
    use aepic_core::harness::trigger_env_key;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// Serializes tests that mutate the process environment or identity.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn test_dir(tag: &str) -> PathBuf {
        let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp");
        std::fs::create_dir_all(&parent).unwrap();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = parent.join(format!(
            "aepic-harness-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn command_guard_controls_executor_dispatch() {
        fn only_state(line: &str) -> Result<(), String> {
            if line == "state" {
                Ok(())
            } else {
                Err("not authorized".into())
            }
        }

        let calls = std::cell::Cell::new(0);
        let authorized = std::cell::Cell::new(true);
        let exec = |line: &str| {
            calls.set(calls.get() + 1);
            format!("ok {line}")
        };
        assert_eq!(
            dispatch("click 1 1", Some(only_state), || authorized.get(), &exec).as_deref(),
            Some("err not authorized")
        );
        assert_eq!(calls.get(), 0);
        assert_eq!(
            dispatch("state", Some(only_state), || authorized.get(), &exec).as_deref(),
            Some("ok state")
        );
        assert_eq!(calls.get(), 1);
        assert_eq!(
            dispatch("click 1 1", None, || authorized.get(), &exec).as_deref(),
            Some("ok click 1 1")
        );
        authorized.set(false);
        assert_eq!(
            dispatch("state", Some(only_state), || authorized.get(), &exec),
            None
        );
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn unbound_protocol_is_inert() {
        let _guard = ENV_LOCK.lock().unwrap();
        identify("com.example.test", "0.0.0");
        std::env::remove_var(trigger_env_key("com.example.test", &own_build_hash()));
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
        let key = trigger_env_key("com.example.test", &own_build_hash());
        let dir = test_dir("bound");
        let trigger = dir.join("com.example.test.trigger");
        std::env::set_var(&key, &trigger);
        let grant =
            host_binding::grant(&trigger, &key, host_binding::current_token().unwrap()).unwrap();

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

        std::env::remove_var(&key);
        grant.revoke().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn foreign_trigger_name_stays_inert() {
        let _guard = ENV_LOCK.lock().unwrap();
        let id = "com.example.weird id";
        identify(id, "0.0.0");
        let key = trigger_env_key(id, &own_build_hash());
        let dir = test_dir("foreign");
        // Even a matching key must point to the expected file name.
        let foreign = dir.join("com.example.other.trigger");
        std::env::set_var(&key, &foreign);
        let own_token = host_binding::current_token().unwrap();
        let foreign_grant = host_binding::grant(&foreign, &key, own_token).unwrap();
        assert!(trigger_path().is_none());
        assert!(ready_path().is_none());
        mark_ready();
        assert!(!dir.join("com.example.other.trigger.ready").exists());

        let own = dir.join("com.example.weird_id.trigger");
        std::env::set_var(&key, &own);
        let own_grant = host_binding::grant(&own, &key, own_token).unwrap();
        assert_eq!(trigger_path(), Some(own));

        std::env::remove_var(&key);
        own_grant.revoke().unwrap();
        foreign_grant.revoke().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn env_without_identity_stays_inert() {
        let _guard = ENV_LOCK.lock().unwrap();
        reset_identity();
        let dir = test_dir("noid");
        // Env present but `identify` never ran (foreign build, or a
        // poll before panel init): the channel must stay unbound.
        let trigger = dir.join("com.example.test.trigger");
        let key = trigger_env_key("com.example.test", "0123456789abcdef");
        std::env::set_var(&key, &trigger);
        assert!(trigger_path().is_none());
        assert!(ready_path().is_none());
        mark_ready();
        assert!(!dir.join("com.example.test.trigger.ready").exists());
        std::env::remove_var(&key);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_exact_id_and_build_bind_the_trigger() {
        let _guard = ENV_LOCK.lock().unwrap();
        let id = "a/b";
        let build = "0123456789abcdef";
        let dir = test_dir("binding");
        let trigger = dir.join("a_b.trigger");
        let ready = dir.join("a_b.trigger.ready");
        let result = dir.join("a_b.trigger.result");
        let key = trigger_env_key(id, build);
        let grant =
            host_binding::grant(&trigger, &key, host_binding::current_token().unwrap()).unwrap();
        let set_identity = |id: &str, build: &str| {
            *IDENTITY.lock().unwrap() = Some((id.into(), "0.0.0".into(), build.into()));
        };
        let assert_inert = || {
            mark_ready();
            append_result("ok ping");
            assert!(take_commands().is_none());
            assert!(!ready.exists());
            assert!(!result.exists());
            assert_eq!(std::fs::read_to_string(&trigger).unwrap(), "invoke ping\n");
        };

        std::fs::write(&trigger, "invoke ping\n").unwrap();
        std::env::set_var(&key, &trigger);
        set_identity("a_b", build);
        assert_inert();
        set_identity(id, "fedcba9876543210");
        assert_inert();

        set_identity(id, build);
        std::env::remove_var(&key);
        std::env::set_var("AE_E2E_TRIGGER", &trigger);
        assert_inert();
        std::env::remove_var("AE_E2E_TRIGGER");

        let legacy = "AE_E2E_TRIGGER_V2_0123456789abcdef_612f62";
        std::env::set_var(legacy, &trigger);
        assert_inert();
        std::env::remove_var(legacy);

        std::env::set_var(&key, &trigger);
        mark_ready();
        append_result("ok ping");
        assert!(ready.is_file());
        assert_eq!(std::fs::read_to_string(&result).unwrap(), "ok ping\n");
        std::fs::write(&trigger, "invoke pi").unwrap();
        assert!(take_commands().is_none());
        assert_eq!(std::fs::read_to_string(&trigger).unwrap(), "invoke pi");
        std::fs::write(&trigger, "invoke ping\n").unwrap();
        assert_eq!(take_commands(), Some(vec!["invoke ping".to_string()]));
        assert!(!trigger.exists());
        assert!(take_commands().is_none());
        std::env::remove_var(&key);
        reset_identity();
        grant.revoke().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_build_requires_owned_host_generation() {
        use std::cell::Cell;
        use std::rc::Rc;

        const FOREIGN_RECEIVER: &str = "AEPIC_TEST_FOREIGN_RECEIVER";
        const REFUSAL: &str = "foreign receiver refused inherited binding";
        let _guard = ENV_LOCK.lock().unwrap();
        let id = "com.example.hostbinding";
        identify(id, "0.0.0");
        let key = trigger_env_key(id, &own_build_hash());
        if let Some(trigger) = std::env::var_os(FOREIGN_RECEIVER) {
            assert_eq!(std::env::var_os(&key), Some(trigger));
            assert!(trigger_path().is_none());
            mark_ready();
            assert!(take_commands().is_none());
            append_result("err unexpected foreign result");
            println!("{REFUSAL}");
            return;
        }
        let dir = test_dir("host");
        let trigger = dir.join("com.example.hostbinding.trigger");
        let ready = dir.join("com.example.hostbinding.trigger.ready");
        let result = dir.join("com.example.hostbinding.trigger.result");
        std::env::set_var(&key, &trigger);
        std::fs::write(&trigger, "invoke ping\n").unwrap();

        let calls = Rc::new(Cell::new(0));
        let executor_calls = Rc::clone(&calls);
        set_executor(Box::new(move |line| {
            assert_eq!(line, "invoke ping");
            executor_calls.set(executor_calls.get() + 1);
            "ok {\"pong\":true}".into()
        }));
        let assert_inert = || {
            poll_ready();
            poll();
            assert_eq!(calls.get(), 0);
            assert!(!ready.exists());
            assert!(!result.exists());
            assert_eq!(std::fs::read_to_string(&trigger).unwrap(), "invoke ping\n");
        };
        assert_inert();
        let own = host_binding::current_token().unwrap();
        let mut foreign = own;
        foreign[7] ^= 1;
        let foreign_grant = host_binding::grant(&trigger, &key, foreign).unwrap();
        assert_inert();
        foreign_grant.revoke().unwrap();

        let grant = host_binding::grant(&trigger, &key, own).unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "harness::tests::same_build_requires_owned_host_generation",
                "--nocapture",
            ])
            .env(FOREIGN_RECEIVER, &trigger)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&child.stdout);
        assert!(
            child.status.success() && stdout.contains(REFUSAL),
            "foreign receiver did not verify refusal: {stdout}\n{}",
            String::from_utf8_lossy(&child.stderr)
        );
        assert!(!ready.exists());
        assert!(!result.exists());
        assert_eq!(std::fs::read_to_string(&trigger).unwrap(), "invoke ping\n");
        poll();
        poll();
        assert!(ready.is_file());
        assert!(!trigger.exists());
        assert_eq!(calls.get(), 1);
        let pong = "ok {\"pong\":true}\n";
        assert_eq!(std::fs::read_to_string(&result).unwrap(), pong);
        grant.revoke().unwrap();
        std::fs::write(&trigger, "invoke ping\n").unwrap();
        poll();
        assert_eq!(calls.get(), 1);
        assert_eq!(std::fs::read_to_string(&trigger).unwrap(), "invoke ping\n");
        assert_eq!(std::fs::read_to_string(&result).unwrap(), pong);

        EXECUTOR.with(|slot| *slot.borrow_mut() = None);
        std::env::remove_var(&key);
        reset_identity();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// #153: abnormal CLI termination leaves the `.owner` record behind
    /// with the deadline unexpired and the host generation unchanged.
    /// The grant names the issuer's process generation, so once that
    /// issuer is gone the channel authorizes nothing: queued commands
    /// stay in the trigger file, no ready marker or result appears, and
    /// the executor never runs. A live issuer on a fresh grant still
    /// works (control).
    #[test]
    fn dead_cli_issuer_leaves_commands_undelivered() {
        use std::cell::Cell;
        use std::rc::Rc;
        use std::time::{Duration, Instant};

        let _guard = ENV_LOCK.lock().unwrap();
        let id = "com.example.deadcli";
        identify(id, "0.0.0");
        let key = trigger_env_key(id, &own_build_hash());
        let dir = test_dir("deadcli");
        let trigger = dir.join("com.example.deadcli.trigger");
        let ready = dir.join("com.example.deadcli.trigger.ready");
        let result = dir.join("com.example.deadcli.trigger.result");
        std::env::set_var(&key, &trigger);
        std::fs::write(&trigger, "invoke ping\ninvoke ping\n").unwrap();

        let calls = Rc::new(Cell::new(0));
        let executor_calls = Rc::clone(&calls);
        set_executor(Box::new(move |line| {
            executor_calls.set(executor_calls.get() + 1);
            format!("ok {line}")
        }));

        // The grant names a stand-in CLI process generation.
        let mut cli = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let issuer = cli.id();
        let token = host_binding::current_token().unwrap();
        let grant = host_binding::grant_until_issuer(
            &trigger,
            &key,
            token,
            Instant::now() + Duration::from_secs(60),
            issuer,
        )
        .unwrap();

        // Abnormal termination: the record stays, the deadline is far
        // from expiry, the host generation is unchanged.
        cli.kill().unwrap();
        cli.wait().unwrap();
        assert!(host_binding::grant_path(&trigger).is_file());
        assert!(!host_binding::permits(&trigger, &key, token));

        poll_ready();
        poll();
        poll();
        assert_eq!(calls.get(), 0, "dead issuer must not dispatch");
        assert!(!ready.exists());
        assert!(!result.exists());
        assert_eq!(
            std::fs::read_to_string(&trigger).unwrap(),
            "invoke ping\ninvoke ping\n"
        );

        // Control: a live issuer with a fresh grant delivers the batch.
        grant.revoke().unwrap();
        let mut live = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let live_grant = host_binding::grant_until_issuer(
            &trigger,
            &key,
            token,
            Instant::now() + Duration::from_secs(60),
            live.id(),
        )
        .unwrap();
        assert!(host_binding::permits(&trigger, &key, token));
        poll();
        assert_eq!(calls.get(), 2);
        assert_eq!(
            std::fs::read_to_string(&result).unwrap(),
            "ok invoke ping\nok invoke ping\n"
        );
        assert!(!trigger.exists());

        live_grant.revoke().unwrap();
        live.kill().unwrap();
        live.wait().unwrap();
        EXECUTOR.with(|slot| *slot.borrow_mut() = None);
        std::env::remove_var(&key);
        reset_identity();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// #153 audit: the issuer exits but stays unreaped (zombie) — its
    /// start token still matches, so only the liveness read in the same
    /// observation keeps queued commands undelivered. The child is never
    /// waited on until after the assertions, guaranteeing the zombie
    /// window; the live-issuer control still delivers.
    #[test]
    fn zombie_cli_issuer_leaves_commands_undelivered() {
        use std::cell::Cell;
        use std::rc::Rc;
        use std::time::{Duration, Instant};

        let _guard = ENV_LOCK.lock().unwrap();
        let id = "com.example.zombiecli";
        identify(id, "0.0.0");
        let key = trigger_env_key(id, &own_build_hash());
        let dir = test_dir("zombiecli");
        let trigger = dir.join("com.example.zombiecli.trigger");
        let ready = dir.join("com.example.zombiecli.trigger.ready");
        let result = dir.join("com.example.zombiecli.trigger.result");
        std::env::set_var(&key, &trigger);
        std::fs::write(&trigger, "invoke ping\ninvoke ping\n").unwrap();

        let calls = Rc::new(Cell::new(0));
        let executor_calls = Rc::clone(&calls);
        set_executor(Box::new(move |line| {
            executor_calls.set(executor_calls.get() + 1);
            format!("ok {line}")
        }));

        let mut cli = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let token = host_binding::current_token().unwrap();
        let grant = host_binding::grant_until_issuer(
            &trigger,
            &key,
            token,
            Instant::now() + Duration::from_secs(60),
            cli.id(),
        )
        .unwrap();
        assert!(host_binding::permits(&trigger, &key, token));

        // Exit without reaping: kill only, no wait — the child remains
        // a zombie and keeps its recorded start token.
        cli.kill().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while host_binding::permits(&trigger, &key, token) {
            assert!(
                Instant::now() < deadline,
                "zombie issuer still permitted after exit"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        // Owner record, host generation, and deadline are all intact —
        // only the issuer's liveness refuses the grant.
        assert!(host_binding::grant_path(&trigger).is_file());

        poll_ready();
        poll();
        poll();
        assert_eq!(calls.get(), 0, "zombie issuer must not dispatch");
        assert!(!ready.exists());
        assert!(!result.exists());
        assert_eq!(
            std::fs::read_to_string(&trigger).unwrap(),
            "invoke ping\ninvoke ping\n"
        );

        // Control: a live issuer on a fresh grant still delivers.
        grant.revoke().unwrap();
        let mut live = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let live_grant = host_binding::grant_until_issuer(
            &trigger,
            &key,
            token,
            Instant::now() + Duration::from_secs(60),
            live.id(),
        )
        .unwrap();
        assert!(host_binding::permits(&trigger, &key, token));
        poll();
        assert_eq!(calls.get(), 2);
        assert_eq!(
            std::fs::read_to_string(&result).unwrap(),
            "ok invoke ping\nok invoke ping\n"
        );
        assert!(!trigger.exists());

        live_grant.revoke().unwrap();
        live.kill().unwrap();
        live.wait().unwrap();
        cli.wait().unwrap();
        EXECUTOR.with(|slot| *slot.borrow_mut() = None);
        std::env::remove_var(&key);
        reset_identity();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// #153: issuer death between commands of one batch stops the rest.
    /// The trigger file is already drained when the first command runs,
    /// so the per-command re-check is what keeps the second command
    /// from executing.
    #[test]
    fn issuer_death_mid_batch_stops_remaining_commands() {
        use std::cell::{Cell, RefCell};
        use std::rc::Rc;
        use std::time::{Duration, Instant};

        let _guard = ENV_LOCK.lock().unwrap();
        let id = "com.example.midbatch";
        identify(id, "0.0.0");
        let key = trigger_env_key(id, &own_build_hash());
        let dir = test_dir("midbatch");
        let trigger = dir.join("com.example.midbatch.trigger");
        let result = dir.join("com.example.midbatch.trigger.result");
        std::env::set_var(&key, &trigger);
        std::fs::write(&trigger, "invoke ping\ninvoke ping\n").unwrap();

        let cli = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let issuer = cli.id();
        let token = host_binding::current_token().unwrap();
        let grant = host_binding::grant_until_issuer(
            &trigger,
            &key,
            token,
            Instant::now() + Duration::from_secs(60),
            issuer,
        )
        .unwrap();

        let calls = Rc::new(Cell::new(0));
        let child = Rc::new(RefCell::new(Some(cli)));
        let executor_calls = Rc::clone(&calls);
        let executor_child = Rc::clone(&child);
        set_executor(Box::new(move |line| {
            executor_calls.set(executor_calls.get() + 1);
            // The CLI dies while the first command is in flight.
            if let Some(mut cli) = executor_child.borrow_mut().take() {
                let _ = cli.kill();
                let _ = cli.wait();
            }
            format!("ok {line}")
        }));

        poll();
        assert_eq!(calls.get(), 1, "only the in-flight command ran");
        // The result channel is bound to the same grant, so the
        // in-flight command's result cannot be written either once the
        // issuer is gone — fail closed, not partial delivery.
        assert!(!result.exists());
        assert!(!trigger.exists(), "batch was drained before dispatch");

        grant.revoke().unwrap();
        EXECUTOR.with(|slot| *slot.borrow_mut() = None);
        std::env::remove_var(&key);
        reset_identity();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
