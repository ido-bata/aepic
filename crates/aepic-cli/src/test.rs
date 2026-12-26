//! `aepic test --unit | --e2e` — verification entry points.
//!
//! `--unit` runs `cargo test` (the build.rs TS pipeline is part of the
//! build, so typecheck + stub generation are covered). `--e2e` builds
//! with the `e2e` feature, installs the bundle, launches After Effects
//! requesting background placement (`open -g`), then runs the
//! project's `tests/smoke.mjs` protocol assertions.
//!
//! Session safety contract:
//! - one `aepic test --e2e` per machine at a time (shared AE host is
//!   used exclusively via `$TMPDIR/aepic-e2e.lock`);
//! - an already-running After Effects is refused before install: the
//!   run launches its own disposable instance, and the running check
//!   fails closed on any `pgrep` error;
//! - the protocol channel is per-plugin
//!   (`$TMPDIR/aepic-e2e-<id>.trigger`) and the ready marker must name
//!   this project's `plugin.identifier`, so stale markers, foreign
//!   plugins, and concurrent runs cannot produce a false PASS;
//! - App Nap is only disabled when this command launched AE, and the
//!   previous `NSAppSleepDisabled` value is restored afterwards;
//! - the plugin-side `e2e_session` invoker refuses to run against a
//!   project that already has content, so user work is never modified.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use crate::project::ProjectConfig;

const USAGE: &str = "\
Usage: aepic test [--unit | --e2e]

  (no flags)  same as --unit: cargo test, no AE required
  --unit      cargo test (includes the TS pipeline via build.rs)
  --e2e       build+install an e2e plugin, launch AE, run tests/smoke.mjs
";

/// How long to wait for AE launch + plugin load + panel creation.
const READY_TIMEOUT: Duration = Duration::from_secs(120);

pub fn run(args: &[String]) -> ExitCode {
    let mode = match args.first().map(String::as_str) {
        // Bare `aepic test` is the AE-independent default: unit tests.
        None | Some("--unit") => Mode::Unit,
        Some("--e2e") => Mode::E2e,
        Some("-h") | Some("--help") | Some("help") => {
            print!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some(other) => {
            eprintln!("error: unknown option '{other}'\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };

    let cfg = match ProjectConfig::load(Path::new(".")) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    match mode {
        Mode::Unit => unit(&cfg),
        Mode::E2e => e2e(&cfg),
    }
}

enum Mode {
    Unit,
    E2e,
}

fn unit(cfg: &ProjectConfig) -> ExitCode {
    // No `plugin-bundle`: its `-Wl,-bundle` link arg would also apply to
    // the test executable and make it non-runnable.
    match Command::new("cargo")
        .args(["test"])
        .current_dir(&cfg.dir)
        .status()
    {
        Ok(s) if s.success() => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

fn e2e(cfg: &ProjectConfig) -> ExitCode {
    let _lock = match SessionLock::acquire() {
        Ok(lock) => lock,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    // 1. Resolve AE and refuse to drive a session that is already
    //    running — the run must own a disposable instance, and the
    //    running check fails closed so an indeterminate state cannot
    //    silently proceed into install.
    let Some(ae_app) = find_after_effects() else {
        eprintln!("error: no After Effects install found in /Applications");
        return ExitCode::FAILURE;
    };
    if let Err(e) = require_idle_ae() {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }

    // 2. Clear this plugin's protocol files before anything else can
    //    write them: a stale file left over from a previous run must be
    //    gone before launch, and a removal failure aborts the run so it
    //    cannot be mistaken for a fresh marker later.
    let trigger = trigger_path(cfg);
    let result = result_path(&trigger);
    let ready = ready_path(&trigger);
    for path in [&trigger, &result, &ready] {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                eprintln!(
                    "error: cannot remove stale e2e protocol file {}: {e}",
                    path.display()
                );
                return ExitCode::FAILURE;
            }
        }
    }

    // 3. Build + install the e2e-featured plugin; the installed binary
    //    is verified byte-identical to the build output so a stale
    //    install cannot fake a pass.
    if let Err(e) = crate::build::execute(cfg, true, true, false, None) {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }

    // Fingerprint the installed executable; the plugin reports the same
    // value in its ready marker, so a stale build still resident in a
    // running AE is rejected instead of producing a false PASS. Without
    // the fingerprint that check is blind, so launch is refused.
    let expected_build = crate::build::installed_exe_path(cfg, None)
        .and_then(|p| std::fs::read(p).ok())
        .map(|bytes| format!("{:016x}", aepic_core::harness::fnv1a64(&bytes)));
    let Some(expected_build) = expected_build else {
        eprintln!("error: installed e2e plugin binary is unreadable; refusing to launch AE");
        return ExitCode::FAILURE;
    };

    // 4. The build above can take minutes — AE may have been started in
    //    the meantime, so the idle check runs again immediately before
    //    launch. `open -g` requests a background launch (it does not
    //    guarantee no focus steal). App Nap is only disabled for an
    //    instance we launch ourselves, and restored afterwards.
    if let Err(e) = require_idle_ae() {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }
    println!("launching {} (background requested)", ae_app.display());
    let mut app_nap = disable_app_nap(&ae_app);
    let ok = Command::new("open")
        .arg("-g")
        .arg(&ae_app)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        restore_app_nap(app_nap.take());
        eprintln!("error: failed to launch After Effects");
        return ExitCode::FAILURE;
    }

    // 5. Wait for the e2e plugin to signal readiness *with its
    //    identity*. A marker from another plugin or an older session is
    //    rejected instead of producing a false PASS.
    let ready_result = wait_ready(
        &ready,
        &cfg.id,
        Some(expected_build.as_str()),
        READY_TIMEOUT,
    );
    let code = match ready_result {
        Ok(()) => {
            let script = cfg.dir.join("tests/smoke.mjs");
            if !script.is_file() {
                eprintln!("error: {} not found", script.display());
                ExitCode::FAILURE
            } else {
                let status = Command::new("node")
                    .arg(&script)
                    .arg(&cfg.dir)
                    .env("AE_E2E_TRIGGER", &trigger)
                    .status();
                match status {
                    Ok(s) if s.success() => ExitCode::SUCCESS,
                    _ => ExitCode::FAILURE,
                }
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    };
    // Test assets live in $TMPDIR; remove them on success and failure
    // so repeated runs never inherit stale protocol state.
    let _ = std::fs::remove_file(&trigger);
    let _ = std::fs::remove_file(&result);
    let _ = std::fs::remove_file(&ready);
    restore_app_nap(app_nap.take());
    code
}

/// Highest-versioned AE install. AE ships as either
/// `/Applications/Adobe After Effects <ver>.app` or a folder
/// `/Applications/Adobe After Effects <ver>/<name>.app` (CC-style
/// nested layout); string sort puts 2027 after 2026.
fn find_after_effects() -> Option<PathBuf> {
    let apps = PathBuf::from("/Applications");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(&apps).ok()?.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("Adobe After Effects") {
            continue;
        }
        if path.extension().is_some_and(|e| e == "app") {
            found.push(path);
        } else if path.is_dir() {
            if let Ok(inner) = std::fs::read_dir(&path) {
                for e in inner.flatten() {
                    let p = e.path();
                    if p.extension().is_some_and(|x| x == "app")
                        && e.file_name().to_string_lossy().contains("After Effects")
                        && !e.file_name().to_string_lossy().contains("Render Engine")
                    {
                        found.push(p);
                    }
                }
            }
        }
    }
    found.into_iter().max()
}

/// Previous `NSAppSleepDisabled` value, restored by [`restore_app_nap`].
/// `None` inner = the key was unset before we wrote it.
struct AppNapGuard {
    bundle_id: String,
    previous: Option<String>,
}

/// Disables App Nap for `app` so the panel's protocol timer keeps
/// firing while AE sits hidden in the background (`open -g`). Returns
/// a guard restoring the prior preference; `None` when the bundle id
/// cannot be determined (nothing was changed).
fn disable_app_nap(app: &Path) -> Option<AppNapGuard> {
    let info = app.join("Contents/Info.plist");
    let info = info.to_str()?;
    let out = Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", "Print :CFBundleIdentifier", info])
        .output()
        .ok()?;
    let bundle_id = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if bundle_id.is_empty() {
        return None;
    }
    let previous = Command::new("defaults")
        .args(["read", &bundle_id, "NSAppSleepDisabled"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let _ = Command::new("defaults")
        .args(["write", &bundle_id, "NSAppSleepDisabled", "-bool", "YES"])
        .status();
    Some(AppNapGuard {
        bundle_id,
        previous,
    })
}

fn restore_app_nap(guard: Option<AppNapGuard>) {
    let Some(guard) = guard else { return };
    match guard.previous.as_deref() {
        // `defaults read` prints booleans as 1/0; restore as -bool so
        // the preference type is preserved.
        Some(value) => {
            let on = matches!(value, "1" | "true" | "YES" | "yes");
            let _ = Command::new("defaults")
                .args([
                    "write",
                    &guard.bundle_id,
                    "NSAppSleepDisabled",
                    "-bool",
                    if on { "YES" } else { "NO" },
                ])
                .status();
        }
        None => {
            let _ = Command::new("defaults")
                .args(["delete", &guard.bundle_id, "NSAppSleepDisabled"])
                .status();
        }
    }
}

/// Whether an AE main process is running, fail-closed across versions.
/// `pgrep -f` matches the full command line; `( |$)` keeps helper
/// executables sharing `Contents/MacOS` (crashpad, dynamiclink — they
/// linger after the app quits) from faking a running instance, without
/// depending on the resolved bundle path or version. Exit 0 = match,
/// 1 = no match; every other outcome is an error so the caller aborts
/// instead of guessing.
fn ae_running() -> Result<bool, String> {
    match Command::new("pgrep")
        .args(["-f", r"/Contents/MacOS/After Effects( |$)"])
        .stdout(std::process::Stdio::null())
        .status()
    {
        Ok(status) => match status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            other => Err(format!("pgrep exited with code {other:?}")),
        },
        Err(e) => Err(format!("pgrep failed to run: {e}")),
    }
}

/// Fails unless After Effects is confirmed not running — both the
/// running check and its failure mode are treated as fatal so an
/// in-use (or indeterminate) session is never driven.
fn require_idle_ae() -> Result<(), String> {
    match ae_running() {
        Ok(true) => Err(
            "After Effects is already running; quit it before `aepic test --e2e` \
             so the run cannot touch an in-use session"
                .to_string(),
        ),
        Ok(false) => Ok(()),
        Err(e) => Err(format!(
            "cannot check whether After Effects is running: {e}"
        )),
    }
}

/// Per-plugin protocol path: `$TMPDIR/aepic-e2e-<sanitized id>.trigger`.
/// Must match `aepic_panel::harness::session_trigger_path` — the plugin
/// derives the same path from its `aepic.toml` identifier.
fn trigger_path(cfg: &ProjectConfig) -> PathBuf {
    if let Some(path) = std::env::var_os("AE_E2E_TRIGGER") {
        return PathBuf::from(path);
    }
    let tmp = std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into());
    PathBuf::from(tmp).join(format!("aepic-e2e-{}.trigger", sanitize_id(&cfg.id)))
}

fn result_path(trigger: &Path) -> PathBuf {
    let mut p = trigger.as_os_str().to_os_string();
    p.push(".result");
    PathBuf::from(p)
}

/// `<trigger>.ready` — written by the e2e plugin as
/// `ready <plugin id> <version>` once its panel polls.
fn ready_path(trigger: &Path) -> PathBuf {
    let mut p = trigger.as_os_str().to_os_string();
    p.push(".ready");
    PathBuf::from(p)
}

/// Keeps path-safe characters; everything else becomes `_`.
/// Must match `aepic_panel::harness::sanitize_id`.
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

/// Parses a ready-marker line: `ready <plugin id> <version> <build hash>`.
fn parse_ready(content: &str) -> Option<(&str, &str, &str)> {
    let mut parts = content.split_whitespace();
    if parts.next()? != "ready" {
        return None;
    }
    let id = parts.next()?;
    let version = parts.next()?;
    let build = parts.next()?;
    Some((id, version, build))
}

/// Waits for the ready marker, then verifies it names `expected_id`.
/// A marker from a different plugin (or an unparseable one) fails
/// immediately — waiting longer cannot fix a wrong target.
fn wait_ready(
    path: &Path,
    expected_id: &str,
    expected_build: Option<&str>,
    timeout: Duration,
) -> Result<(), String> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if let Ok(content) = std::fs::read_to_string(path) {
            return match parse_ready(&content) {
                Some((id, _version, build))
                    if id == expected_id && expected_build.is_none_or(|want| build == want) =>
                {
                    Ok(())
                }
                Some((id, _version, _build)) if id != expected_id => Err(format!(
                    "e2e plugin identity mismatch: expected `{expected_id}`, \
                     ready marker reports `{id}` (wrong plugin or stale build?)"
                )),
                Some((_id, _version, build)) => Err(format!(
                    "e2e build mismatch: installed plugin build `{build}` does not \
                     match the ready marker — AE is likely running a stale \
                     build; restart AE and retry"
                )),
                None => Err(format!(
                    "e2e ready marker at {} is malformed: {:?}",
                    path.display(),
                    content.trim()
                )),
            };
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(format!(
        "e2e plugin did not become ready within {}s\n       \
         AE may still be launching, showing a startup dialog, or running a non-e2e build",
        timeout.as_secs()
    ))
}

/// Exclusive session lock for the shared AE host. Stale locks (dead
/// pid) are reclaimed; a live holder fails the run before any change.
struct SessionLock {
    path: PathBuf,
}

impl SessionLock {
    fn acquire() -> Result<Self, String> {
        let tmp = std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into());
        let path = PathBuf::from(tmp).join("aepic-e2e.lock");
        match Self::try_create(&path) {
            Ok(()) => Ok(Self { path }),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if lock_holder_alive(&path) {
                    let pid = std::fs::read_to_string(&path)
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    return Err(format!(
                        "another `aepic test --e2e` is running (pid {pid}); \
                         the shared AE host is used exclusively"
                    ));
                }
                let _ = std::fs::remove_file(&path);
                Self::try_create(&path)
                    .map(|()| Self { path })
                    .map_err(|e| format!("e2e session lock: {e}"))
            }
            Err(e) => Err(format!("e2e session lock: {e}")),
        }
    }

    fn try_create(path: &Path) -> std::io::Result<()> {
        let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
        writeln!(f, "{}", std::process::id())?;
        Ok(())
    }
}

impl Drop for SessionLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn lock_holder_alive(path: &Path) -> bool {
    let Ok(content) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(pid) = content.trim().parse::<u32>() else {
        return false;
    };
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_keeps_path_safe_chars() {
        assert_eq!(sanitize_id("com.example.my-tool"), "com.example.my-tool");
        assert_eq!(sanitize_id("com exämple/x"), "com_ex_mple_x");
        assert_eq!(sanitize_id("a/b\\c"), "a_b_c");
    }

    #[test]
    fn trigger_path_is_per_plugin() {
        let cfg = ProjectConfig {
            dir: PathBuf::from("."),
            plugin_name: "P".into(),
            match_name: "M".into(),
            id: "com.example.p".into(),
            version: "0.1.0".into(),
            panel_title: "P".into(),
            scripts_entry: "scripts/ae.ts".into(),
            ae_plugins_dir: None,
            crate_name: "p".into(),
        };
        let p = trigger_path(&cfg);
        assert!(p
            .to_string_lossy()
            .contains("aepic-e2e-com.example.p.trigger"));
    }

    #[test]
    fn parse_ready_accepts_marker() {
        assert_eq!(
            parse_ready("ready com.example.p 0.1.0 abc123\n"),
            Some(("com.example.p", "0.1.0", "abc123"))
        );
        assert_eq!(parse_ready("ready only-id\n"), None);
        assert_eq!(parse_ready("ready id ver\n"), None);
        assert_eq!(parse_ready("ok whatever\n"), None);
        assert_eq!(parse_ready(""), None);
    }

    #[test]
    fn wait_ready_rejects_foreign_identity() {
        let dir = std::env::temp_dir().join(format!("aepic-ready-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ready = dir.join("x.ready");
        std::fs::write(&ready, "ready com.other.plugin 0.1.0 h1\n").unwrap();
        let err = wait_ready(&ready, "com.example.p", None, Duration::from_secs(1)).unwrap_err();
        assert!(err.contains("identity mismatch"), "{err}");
        assert!(err.contains("com.other.plugin"), "{err}");

        std::fs::write(&ready, "garbage line\n").unwrap();
        assert!(wait_ready(&ready, "com.example.p", None, Duration::from_secs(1)).is_err());

        std::fs::write(&ready, "ready com.example.p 0.1.0 h1\n").unwrap();
        assert!(wait_ready(&ready, "com.example.p", None, Duration::from_secs(1)).is_ok());

        // Same plugin id but a different build fingerprint must fail —
        // that is the stale-build case.
        let err = wait_ready(
            &ready,
            "com.example.p",
            Some("deadbeef"),
            Duration::from_secs(1),
        )
        .unwrap_err();
        assert!(err.contains("build mismatch"), "{err}");
        assert!(wait_ready(&ready, "com.example.p", Some("h1"), Duration::from_secs(1)).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_lock_excludes_concurrent_runs() {
        let dir = std::env::temp_dir().join(format!("aepic-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("aepic-e2e.lock");
        SessionLock::try_create(&path).unwrap();
        // Holder pid is this (live) process -> acquire must fail.
        assert!(lock_holder_alive(&path));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
