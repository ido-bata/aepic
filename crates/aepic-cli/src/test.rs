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
//! - the protocol channel is run-scoped
//!   (`$TMPDIR/aepic-e2e-run-<run>/<plugin>.trigger`) and is granted
//!   to the AE launch via `AE_E2E_TRIGGER_V2_<build>_<hex UTF-8 plugin id>`
//!   in `open --env`. Panels without their matching binding stay inert
//!   (no ready marker, no drain, no result writes). The unscoped
//!   `AE_E2E_TRIGGER` is passed only to the Node smoke runner;
//! - ownership requires a sole writable stderr holder for the run log,
//!   the launched executable's exact path, and a matching start time
//!   and macOS audit token.
//!   The ready marker must also match the plugin ID, installed build
//!   hash, and that process's PID before command delivery;
//! - cleanup checks ownership before each token-bound signal and
//!   requires a valid PID snapshot to confirm exit. Forced termination or
//!   unconfirmed exit fails the run and preserves diagnostics.
//!   Cleanup also restores App Nap and any pre-existing
//!   same-named bundle in the shared plugins directory;
//! - the plugin-side `session_begin` invoker refuses to run against a
//!   project that already has content, so user work is never modified.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use aepic_build::bundle;

use crate::process_generation::Generation;
use crate::project::ProjectConfig;

const USAGE: &str = "\
Usage: aepic test [--unit | --e2e]

  (no flags)  same as --unit: cargo test, no AE required
  --unit      cargo test (includes the TS pipeline via build.rs)
  --e2e       build+install an e2e plugin, launch AE, run tests/smoke.mjs

Environment:
  AE_E2E_READY_TIMEOUT  seconds to wait for the e2e plugin ready marker
                        (default 120; startup dialogs surface as a
                        timeout, not an extended wait)
";

/// How long to wait for AE launch + plugin load + panel creation.
const READY_TIMEOUT: Duration = Duration::from_secs(120);
/// How long to wait for the idle-hook command path to answer a no-op
/// ping after the ready marker appears.
const PING_TIMEOUT: Duration = Duration::from_secs(30);
/// How long to wait for the launched AE main process to appear.
const AE_PID_TIMEOUT: Duration = Duration::from_secs(60);
/// Grace period for the launched AE to quit before force-terminating
/// the disposable instance.
const QUIT_GRACE: Duration = Duration::from_secs(20);
const QUIT_FORCE_WAIT: Duration = Duration::from_secs(10);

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

    // 2. Build + assemble the e2e-featured plugin WITHOUT installing.
    //    The shared plugins dir is only touched inside the guarded
    //    section below, where a pre-existing same-named bundle is
    //    protected and restored on every exit path.
    let bundle_path = match crate::build::execute(cfg, false, true, false, None) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    // 3. Run-scoped protocol channel. The AE launch binds its path to
    //    the exact plugin ID and build. The `--stderr` log inside the
    //    run dir doubles as the launch ownership proof.
    let run_dir = fresh_run_dir();
    if let Err(e) = std::fs::create_dir_all(&run_dir) {
        eprintln!(
            "error: cannot create e2e run dir {}: {e}",
            run_dir.display()
        );
        return ExitCode::FAILURE;
    }
    let trigger = run_dir.join(format!("{}.trigger", sanitize_id(&cfg.id)));
    let result = result_path(&trigger);
    let ready = ready_path(&trigger);
    let log_path = run_dir.join("ae-stderr.log");

    // Everything the run touched is owned by this guard: on every exit
    // path it re-verifies and quits only the AE processes proven to be
    // this run's, restores the shared plugin placement, removes (or on
    // failure preserves) the run directory, and restores App Nap.
    let mut session = E2eSession {
        run_dir,
        ae: None,
        app_nap: None,
        install: None,
    };

    // A panic inside the session (plugin install, process spawn edge)
    // must not skip cleanup: unwind still runs `finish` so the plugin
    // placement, App Nap, proven AE processes, and run dir are
    // restored before the panic propagates.
    let failed = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_e2e_session(
            &mut session,
            cfg,
            &ae_app,
            &bundle_path,
            &trigger,
            &result,
            &ready,
            &log_path,
        )
    })) {
        Ok(failed) => failed,
        Err(payload) => {
            let _ = session.finish(true);
            std::panic::resume_unwind(payload);
        }
    };
    session.finish(failed)
}

/// The guarded middle of `e2e`: install protection, launch, ownership
/// proof, ready wait, and smoke. Returns `true` when the run failed —
/// cleanup errors are collected separately by [`E2eSession::finish`].
#[allow(clippy::too_many_arguments)]
fn run_e2e_session(
    session: &mut E2eSession,
    cfg: &ProjectConfig,
    ae_app: &Path,
    bundle_path: &Path,
    trigger: &Path,
    result: &Path,
    ready: &Path,
    log_path: &Path,
) -> bool {
    // Protect any pre-existing same-named bundle, then install the
    // e2e build and verify the installed executable is byte-identical
    // to the build output so a stale install cannot fake a pass.
    let (guard, plugins_dir) = match InstallGuard::arm(cfg) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            return true;
        }
    };
    session.install = Some(guard);
    if let Err(e) = install_e2e_bundle(bundle_path, cfg, &plugins_dir) {
        eprintln!("error: {e}");
        return true;
    }
    let Some(expected_build) = crate::build::installed_exe_path(cfg, Some(plugins_dir.clone()))
        .and_then(|p| std::fs::read(p).ok())
        .map(|bytes| format!("{:016x}", aepic_core::harness::fnv1a64(&bytes)))
    else {
        eprintln!("error: installed e2e plugin binary is unreadable; refusing to launch AE");
        return true;
    };

    // The build above can take minutes — AE may have been started in
    // the meantime, so the idle check runs again immediately before
    // launch.
    if let Err(e) = require_idle_ae() {
        eprintln!("error: {e}");
        return true;
    }

    // Launch requesting background placement (`open -g` does not
    // guarantee no focus steal). `--env` grants the run channel;
    // `--stderr` captures AE's own diagnostics AND binds ownership —
    // only this launch's process inherits that file descriptor.
    // App Nap is only disabled for an instance we launch ourselves.
    // Phase timings below distinguish "AE still launching", "a startup
    // dialog is blocking the idle hook", and "the command path is dead
    // after the marker appeared" — a real-AE failure mode the single
    // ready budget could not tell apart.
    let launched = Instant::now();
    println!("launching {} (background requested)", ae_app.display());
    session.app_nap = disable_app_nap(ae_app);
    let ok = ae_launch_command(&cfg.id, &expected_build, trigger)
        .arg("--stderr")
        .arg(log_path)
        .arg(ae_app)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        eprintln!("error: failed to launch After Effects");
        return true;
    }

    let pid = match wait_fd_owned(log_path, AE_PID_TIMEOUT) {
        Ok(Some(pid)) => pid,
        Ok(None) => {
            eprintln!(
                "error: cannot prove AE ownership via writable stderr; refusing delivery and termination"
            );
            return true;
        }
        Err(e) => {
            eprintln!("error: {e}");
            return true;
        }
    };
    let ae = session.ae.insert(AeCandidate::new(pid, log_path, ae_app));
    eprintln!(
        "e2e: AE candidate pid {pid} observed via stderr fd ({:.1}s after launch)",
        launched.elapsed().as_secs_f64()
    );
    if !ae.still_owned() {
        eprintln!("error: could not verify AE ownership before waiting for readiness");
        return true;
    }
    if let Err(e) = wait_ready(ready, &cfg.id, &expected_build, pid, ready_timeout()) {
        eprintln!("error: {e}");
        return true;
    }
    eprintln!(
        "e2e: plugin ready ({:.1}s after launch)",
        launched.elapsed().as_secs_f64()
    );

    // The ready marker only proves the panel's timer fired. A no-op
    // ping through the trigger proves the AEGP idle-hook command path
    // actually drains commands before smoke starts mutating anything.
    if !ae.still_owned() {
        eprintln!("error: could not verify AE ownership before idle ping");
        return true;
    }
    if let Err(e) = wait_pong(trigger, result, PING_TIMEOUT) {
        eprintln!("error: {e}");
        return true;
    }
    eprintln!(
        "e2e: idle command path verified ({:.1}s after launch)",
        launched.elapsed().as_secs_f64()
    );

    // Hand off to smoke only with a clean result channel: the ping's
    // `ok` line must be verifiably gone or the first smoke command —
    // which reads the result file from offset 0 — could consume it as
    // its own response.
    if let Err(e) = handoff_to_smoke(result) {
        eprintln!("error: {e}");
        return true;
    }
    if !ae.still_owned() {
        eprintln!("error: could not verify AE ownership before smoke");
        return true;
    }
    !run_smoke(cfg, trigger)
}

fn ae_launch_command(id: &str, build: &str, trigger: &Path) -> Command {
    let key = aepic_core::harness::trigger_env_key(id, build);
    let mut binding = std::ffi::OsString::from(format!("{key}="));
    binding.push(trigger);
    let mut command = Command::new("open");
    command.env_remove("AE_E2E_TRIGGER");
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .starts_with(aepic_core::harness::TRIGGER_ENV_PREFIX)
        {
            command.env_remove(name);
        }
    }
    command.args(["-g", "--env"]).arg(binding);
    command
}

/// Runs the project's `tests/smoke.mjs` protocol assertions.
/// Returns `true` on success.
fn run_smoke(cfg: &ProjectConfig, trigger: &Path) -> bool {
    let script = cfg.dir.join("tests/smoke.mjs");
    if !script.is_file() {
        eprintln!("error: {} not found", script.display());
        return false;
    }
    matches!(
        Command::new("node")
            .arg(&script)
            .arg(&cfg.dir)
            .env("AE_E2E_TRIGGER", trigger)
            .status(),
        Ok(s) if s.success()
    )
}

/// Installs the assembled e2e bundle into `plugins_dir` and verifies
/// the placed executable is byte-identical to the build output.
fn install_e2e_bundle(
    bundle_path: &Path,
    cfg: &ProjectConfig,
    plugins_dir: &Path,
) -> Result<(), String> {
    let dest = bundle::install(bundle_path, plugins_dir).map_err(|e| e.to_string())?;
    let exe = cfg.crate_name.replace('-', "_");
    let src = bundle_path.join("Contents/MacOS").join(&exe);
    let dst = dest.join("Contents/MacOS").join(&exe);
    let same = std::fs::read(&src)
        .ok()
        .zip(std::fs::read(&dst).ok())
        .is_some_and(|(a, b)| a == b);
    if !same {
        return Err(format!(
            "installed executable at {} does not match the build output",
            dst.display()
        ));
    }
    println!("installed {}", dest.display());
    Ok(())
}

/// Protects a pre-existing same-named bundle in the shared plugins
/// dir: `arm` moves it aside before `bundle::install` can replace it,
/// `restore` removes the e2e bundle and moves the original back.
/// Restoration is verified, not warned — a failure is reported to the
/// caller so the run cannot end as a silent success.
struct InstallGuard {
    dest: PathBuf,
    backup: Option<PathBuf>,
}

impl InstallGuard {
    fn arm(cfg: &ProjectConfig) -> Result<(Self, PathBuf), String> {
        Self::arm_at(&cfg.plugin_name, cfg.ae_plugins_dir.clone())
    }

    fn arm_at(
        plugin_name: &str,
        ae_plugins_dir: Option<PathBuf>,
    ) -> Result<(Self, PathBuf), String> {
        let dir = ae_plugins_dir
            .or_else(bundle::default_plugins_dir)
            .ok_or("no home directory for default plug-in path")?;
        let dest = dir.join(format!("{plugin_name}.bundle"));
        let mut guard = Self { dest, backup: None };
        let backup = dir.join(format!("{plugin_name}.aepic-e2e-backup"));
        if backup.symlink_metadata().is_ok() {
            return Err(format!(
                "stale e2e backup {} exists — a previous run did not restore; \
                 remove it manually before retrying",
                backup.display()
            ));
        }
        if guard.dest.symlink_metadata().is_err() {
            return Ok((guard, dir));
        }
        std::fs::rename(&guard.dest, &backup).map_err(|e| {
            format!(
                "cannot protect existing plugin {}: {e}",
                guard.dest.display()
            )
        })?;
        guard.backup = Some(backup);
        Ok((guard, dir))
    }

    fn restore(self) -> Result<(), String> {
        if self.dest.symlink_metadata().is_ok() {
            remove_path(&self.dest)
                .map_err(|e| format!("cannot remove e2e bundle {}: {e}", self.dest.display()))?;
        }
        if let Some(backup) = self.backup {
            if self.dest.symlink_metadata().is_ok() {
                return Err(format!(
                    "refusing to restore over {} — a bundle appeared during the run",
                    self.dest.display()
                ));
            }
            std::fs::rename(&backup, &self.dest).map_err(|e| {
                format!(
                    "cannot restore {} from {}: {e} — the previous plugin \
                     remains at {}",
                    self.dest.display(),
                    backup.display(),
                    backup.display()
                )
            })?;
        }
        Ok(())
    }
}

/// Removes a file, symlink, or directory tree at `path`.
fn remove_path(path: &Path) -> std::io::Result<()> {
    let meta = path.symlink_metadata()?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// An AE candidate observed with this run's log as writable stderr.
/// Command delivery and signaling require fresh observations.
struct AeCandidate {
    pid: u32,
    generation: Option<Generation>,
    expected_exe: PathBuf,
    /// `ps -o lstart` captured at confirmation; a reused pid reports a
    /// different start time and fails re-verification.
    started: String,
    log: PathBuf,
}

impl AeCandidate {
    fn new(pid: u32, log: &Path, ae_app: &Path) -> Self {
        Self {
            pid,
            generation: Generation::capture(pid),
            expected_exe: ae_app.join("Contents/MacOS/After Effects"),
            started: process_started(pid).unwrap_or_default(),
            log: log.to_path_buf(),
        }
    }

    /// Rechecks ownership before command delivery or signaling.
    fn still_owned(&self) -> bool {
        let Some(generation) = self.generation else {
            return false;
        };
        let Ok(mains) = ae_pids() else {
            return false;
        };
        let in_ae = mains.contains(&self.pid);
        if !in_ae {
            return false;
        }
        let holders = fd_owned_candidates(&stderr_holders(&self.log).unwrap_or_default(), &mains);
        if !self.matches_executable(process_executable(self.pid).as_deref()) {
            return false;
        }
        let started_now = process_started(self.pid);
        self.reverify(in_ae, &holders, started_now.as_deref())
            && Generation::capture(self.pid) == Some(generation)
    }

    fn matches_executable(&self, actual: Option<&Path>) -> bool {
        actual == Some(self.expected_exe.as_path())
    }

    /// Pure re-verification decision, split out so the audit
    /// counterexamples (foreign AE, PID reuse, lost proof) are
    /// testable without live processes.
    fn reverify(&self, in_ae: bool, holders: &[u32], started_now: Option<&str>) -> bool {
        in_ae
            && !self.started.is_empty()
            && started_now == Some(self.started.as_str())
            && holders == [self.pid]
    }
}

fn process_executable(pid: u32) -> Option<PathBuf> {
    let out = Command::new("ps")
        .args(["-ww", "-p", &pid.to_string(), "-o", "comm="])
        .output()
        .ok()?;
    if !out.status.success() || !out.stdout.ends_with(b"\n") || !out.stderr.is_empty() {
        return None;
    }
    let name = std::str::from_utf8(&out.stdout).ok()?.trim();
    (!name.is_empty()).then(|| PathBuf::from(name))
}

/// Start time of `pid` (`ps -o lstart=`), used to detect PID reuse.
fn process_started(pid: u32) -> Option<String> {
    let out = Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    if !out.status.success() || !out.stdout.ends_with(b"\n") || !out.stderr.is_empty() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// PIDs with `path` open for writing on stderr. Partial `lsof` results
/// and diagnostics are errors; exit 1 with no output means no match.
fn stderr_holders(path: &Path) -> Result<Vec<u32>, String> {
    if !path
        .try_exists()
        .map_err(|e| format!("could not check for the run stderr log: {e}"))?
    {
        return Ok(Vec::new());
    }
    let out = Command::new("lsof")
        .args(["-a", "-d", "2", "-Fpfa", "--"])
        .arg(path)
        .output()
        .map_err(|e| format!("lsof failed to run: {e}"))?;
    match out.status.code() {
        Some(0) if out.stderr.is_empty() => {
            let fields = std::str::from_utf8(&out.stdout)
                .map_err(|e| format!("lsof returned invalid field output: {e}"))?;
            parse_stderr_holders(fields)
        }
        Some(1) if out.stdout.is_empty() && out.stderr.is_empty() => Ok(Vec::new()),
        _ => Err(format!(
            "lsof did not complete cleanly ({}): {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )),
    }
}

fn parse_stderr_holders(fields: &str) -> Result<Vec<u32>, String> {
    let bad = || "incomplete or invalid lsof descriptor record".to_string();
    if !fields.is_empty() && !fields.ends_with('\n') {
        return Err(bad());
    }
    let mut lines = fields.lines();
    let mut holders = Vec::new();
    while let Some(header) = lines.next() {
        let pid = header
            .strip_prefix('p')
            .and_then(|p| p.parse::<u32>().ok())
            .filter(|&p| p > 0)
            .ok_or_else(bad)?;
        let fd = lines
            .next()
            .and_then(|f| f.strip_prefix('f'))
            .and_then(|v| v.parse::<u32>().ok())
            .ok_or_else(bad)?;
        match lines.next() {
            Some("aw" | "au") => {
                if fd == 2 {
                    holders.push(pid);
                }
            }
            Some("ar") => {}
            _ => return Err(bad()),
        }
    }
    Ok(holders)
}

/// Intersects writable stderr holders with coarse AE candidates.
/// A candidate still needs an exact executable path and start time.
fn fd_owned_candidates(holders: &[u32], ae_main: &[u32]) -> Vec<u32> {
    holders
        .iter()
        .copied()
        .filter(|p| ae_main.contains(p))
        .collect()
}

/// Waits for the AE main process holding this run's `--stderr` log.
/// Returns `Ok(None)` on timeout. Multiple candidates are ambiguous
/// and fail closed.
fn wait_fd_owned(log: &Path, timeout: Duration) -> Result<Option<u32>, String> {
    let start = Instant::now();
    loop {
        let owned = fd_owned_candidates(&stderr_holders(log)?, &ae_pids()?);
        match owned.len() {
            1 => return Ok(Some(owned[0])),
            0 if start.elapsed() >= timeout => return Ok(None),
            n if n > 1 => {
                return Err(format!(
                    "multiple AE processes hold the run stderr log {owned:?} — \
                     ownership is ambiguous"
                ));
            }
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(500));
    }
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

fn restore_app_nap(guard: Option<AppNapGuard>) -> Result<(), String> {
    let Some(guard) = guard else { return Ok(()) };
    let result = match guard.previous.as_deref() {
        // `defaults read` prints booleans as 1/0; restore as -bool so
        // the preference type is preserved.
        Some(value) => {
            let on = matches!(value, "1" | "true" | "YES" | "yes");
            Command::new("defaults")
                .args([
                    "write",
                    &guard.bundle_id,
                    "NSAppSleepDisabled",
                    "-bool",
                    if on { "YES" } else { "NO" },
                ])
                .status()
        }
        None => Command::new("defaults")
            .args(["delete", &guard.bundle_id, "NSAppSleepDisabled"])
            .status(),
    };
    match result {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!(
            "restoring App Nap for {} failed (exit {s})",
            guard.bundle_id
        )),
        Err(e) => Err(format!(
            "restoring App Nap for {} failed: {e}",
            guard.bundle_id
        )),
    }
}

/// Coarse AE candidates for idle refusal and stderr-holder ambiguity.
/// `pgrep -f` searches the full command line, so a match alone does not
/// identify an executable. Exit 0 means matches; 1 means no matches.
fn ae_pids() -> Result<Vec<u32>, String> {
    let out = Command::new("pgrep")
        .args(["-f", r"/Contents/MacOS/After Effects( |$)"])
        .output()
        .map_err(|e| format!("pgrep failed to run: {e}"))?;
    parse_ae_pids(out.status.code(), &out.stdout, &out.stderr)
}

fn parse_ae_pids(code: Option<i32>, stdout: &[u8], stderr: &[u8]) -> Result<Vec<u32>, String> {
    if code == Some(1) && stdout.is_empty() && stderr.is_empty() {
        return Ok(Vec::new());
    }
    if code != Some(0) || !stderr.is_empty() || !stdout.ends_with(b"\n") {
        return Err(format!(
            "pgrep did not return a complete PID list (code {code:?})"
        ));
    }
    std::str::from_utf8(stdout)
        .map_err(|e| format!("pgrep returned invalid PID output: {e}"))?
        .lines()
        .map(|line| {
            line.trim()
                .parse::<u32>()
                .ok()
                .filter(|&pid| pid > 0)
                .ok_or_else(|| "pgrep returned an invalid PID record".to_string())
        })
        .collect()
}

/// Whether any process matches the coarse AE command-line pattern.
fn ae_running() -> Result<bool, String> {
    ae_pids().map(|pids| !pids.is_empty())
}

fn pid_present(pid: u32) -> Option<bool> {
    let out = Command::new("ps")
        .args(["-ax", "-o", "pid="])
        .output()
        .ok()?;
    if !out.status.success() || !out.stderr.is_empty() {
        return None;
    }
    pid_in_snapshot(pid, std::str::from_utf8(&out.stdout).ok()?)
}

fn pid_in_snapshot(pid: u32, snapshot: &str) -> Option<bool> {
    if !snapshot.ends_with('\n') {
        return None;
    }
    let mut found = false;
    let mut includes_self = false;
    for line in snapshot.lines() {
        let observed = line.trim().parse::<u32>().ok()?;
        found |= observed == pid;
        includes_self |= observed == std::process::id();
    }
    includes_self.then_some(found)
}

fn wait_pid_exit(pid: u32, timeout: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if pid_exited(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    pid_exited(pid)
}

fn pid_exited(pid: u32) -> bool {
    pid_present(pid) == Some(false)
}

fn signal_ae(ae: &AeCandidate, sig: &str) -> bool {
    let number = match sig {
        "TERM" => 15,
        "KILL" => 9,
        _ => return false,
    };
    ae.generation
        .is_some_and(|generation| generation.signal(number))
}

/// Requests termination with `SIGTERM`, which does not guarantee a
/// clean Adobe shutdown. Escalation to `SIGKILL` requires fresh proof.
fn quit_ae(ae: &AeCandidate) -> QuitOutcome {
    quit_with(
        || ae.still_owned(),
        |sig| signal_ae(ae, sig),
        |timeout| wait_pid_exit(ae.pid, timeout),
    )
}

#[derive(Debug, PartialEq, Eq)]
enum QuitOutcome {
    GoneAfterTerm,
    GoneAfterKill,
    Unconfirmed,
}

fn quit_with(
    mut owned: impl FnMut() -> bool,
    mut signal: impl FnMut(&str) -> bool,
    mut exited: impl FnMut(Duration) -> bool,
) -> QuitOutcome {
    for (sig, timeout, outcome) in [
        ("TERM", QUIT_GRACE, QuitOutcome::GoneAfterTerm),
        ("KILL", QUIT_FORCE_WAIT, QuitOutcome::GoneAfterKill),
    ] {
        if !owned() || !signal(sig) {
            return QuitOutcome::Unconfirmed;
        }
        if exited(timeout) {
            return outcome;
        }
    }
    QuitOutcome::Unconfirmed
}

/// Everything a launched e2e AE instance touched, owned by one guard.
/// `finish` runs on every exit path — smoke success, smoke failure,
/// ready timeout, launch failure — and returns the run's exit code:
/// cleanup failures (AE that would not quit, plugin placement that
/// could not be restored, App Nap, run dir) turn even a smoke pass
/// into a failure rather than being warned away.
struct E2eSession {
    run_dir: PathBuf,
    ae: Option<AeCandidate>,
    app_nap: Option<AppNapGuard>,
    install: Option<InstallGuard>,
}

impl E2eSession {
    /// Returns failure if the test run or any of its cleanup failed.
    fn finish(mut self, failed: bool) -> ExitCode {
        let mut errors: Vec<String> = Vec::new();

        if let Some(ae) = self.ae.take() {
            match quit_ae(&ae) {
                QuitOutcome::GoneAfterTerm => eprintln!(
                    "e2e: pid {} disappeared after TERM; clean shutdown not verified",
                    ae.pid
                ),
                QuitOutcome::GoneAfterKill => errors.push(format!(
                    "After Effects (pid {}) required forced termination",
                    ae.pid
                )),
                QuitOutcome::Unconfirmed => errors.push(format!(
                    "could not confirm After Effects (pid {}) exited after an ownership-verified signal",
                    ae.pid
                )),
            }
        }

        if let Some(guard) = self.install.take() {
            if let Err(e) = guard.restore() {
                errors.push(format!("plugin placement restore failed: {e}"));
            }
        }
        if let Err(e) = restore_app_nap(self.app_nap.take()) {
            errors.push(e);
        }

        // Preserve diagnostics if the test or its cleanup has failed.
        if failed || !errors.is_empty() {
            match preserve_run_dir(&self.run_dir) {
                Ok(path) => eprintln!("e2e diagnostics preserved at {}", path.display()),
                Err(e) => errors.push(format!("run dir preservation failed: {e}")),
            }
        } else if let Err(e) = std::fs::remove_dir_all(&self.run_dir) {
            errors.push(format!(
                "run dir cleanup failed: {}: {e}",
                self.run_dir.display()
            ));
        }

        for e in &errors {
            eprintln!("error: cleanup failed: {e}");
        }
        if failed || !errors.is_empty() {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        }
    }
}

fn tmp_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into()))
}

/// `$TMPDIR/<prefix>-<cli pid>-<nanos>` — unique per invocation so
/// channels and preserved diagnostics never collide across runs.
fn unique_tmp_dir(prefix: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    tmp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()))
}

/// Moves a failed run's directory to a preserved, triageable location
/// so trigger/result/ready markers and the AE stderr log survive.
/// Falls back to a recursive copy when rename cannot work.
fn preserve_run_dir(run_dir: &Path) -> Result<PathBuf, String> {
    let dest = unique_tmp_dir("aepic-e2e-failed");
    if std::fs::rename(run_dir, &dest).is_ok() {
        return Ok(dest);
    }
    copy_dir_all(run_dir, &dest).map_err(|e| format!("copy {}: {e}", run_dir.display()))?;
    std::fs::remove_dir_all(run_dir)
        .map_err(|e| format!("remove {} after copy: {e}", run_dir.display()))?;
    Ok(dest)
}

fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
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

/// Fresh per-invocation protocol directory:
/// `$TMPDIR/aepic-e2e-run-<cli pid>-<nanos>/`. Independent runs do not
/// share trigger, result, or ready files.
fn fresh_run_dir() -> PathBuf {
    unique_tmp_dir("aepic-e2e-run")
}

/// `<trigger>.result` — the plugin appends one `ok`/`err` line per
/// command here.
fn result_path(trigger: &Path) -> PathBuf {
    let mut p = trigger.as_os_str().to_os_string();
    p.push(".result");
    PathBuf::from(p)
}

/// `<trigger>.ready` — written by the e2e plugin as
/// `ready <plugin id> <version> <build hash> <host pid>` once its
/// panel polls.
fn ready_path(trigger: &Path) -> PathBuf {
    let mut p = trigger.as_os_str().to_os_string();
    p.push(".ready");
    PathBuf::from(p)
}

/// Trigger file name stem for `id` — shared with the panel harness so
/// both sides of the channel derive the same name.
fn sanitize_id(id: &str) -> String {
    aepic_core::harness::sanitize_trigger_id(id)
}

/// Parses a ready-marker line:
/// `ready <plugin id> <version> <build hash> <host pid>`.
fn parse_ready(content: &str) -> Option<(&str, &str, &str, u32)> {
    let mut parts = content.split_whitespace();
    if parts.next()? != "ready" {
        return None;
    }
    let id = parts.next()?;
    let version = parts.next()?;
    let build = parts.next()?;
    let pid = parts.next()?.parse().ok()?;
    Some((id, version, build, pid))
}

/// Ready-wait budget: `AE_E2E_READY_TIMEOUT` seconds when set to a
/// positive integer, else [`READY_TIMEOUT`]. The budget stays finite
/// either way — a startup dialog surfaces as a timeout with phase
/// timings, not as a silently extended wait.
fn ready_timeout() -> Duration {
    std::env::var("AE_E2E_READY_TIMEOUT")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&s| s > 0)
        .map(Duration::from_secs)
        .unwrap_or(READY_TIMEOUT)
}

/// What the result file currently proves about the ping.
enum PongScan {
    /// A newline-terminated `ok` line was observed.
    Answered,
    /// A newline-terminated `err` line was observed.
    Rejected(String),
    /// No complete response line yet — keep waiting.
    Pending,
}

/// Scans the result file for a *complete* response line. A line counts
/// only when it is terminated by `\n`: the plugin writes each result
/// with a single `writeln!`, so an unterminated tail is a split write
/// still in flight, not an answer. Anything after the first complete
/// `ok`/`err` line is irrelevant — the ping produced exactly one.
fn scan_pong(content: &str) -> PongScan {
    for raw in content.split_inclusive('\n') {
        if !raw.ends_with('\n') {
            break; // unterminated tail: still being written
        }
        let line = raw.trim_end_matches('\n');
        if line.starts_with("err ") {
            return PongScan::Rejected(line.to_string());
        }
        if line == "ok" || line.starts_with("ok ") {
            return PongScan::Answered;
        }
    }
    PongScan::Pending
}

/// Writes `invoke ping` to the trigger and waits for its `ok` result
/// line. The ready marker only proves the panel's NSTimer fired; this
/// proves the AEGP idle-hook poll actually drains the command channel
/// before smoke starts mutating AE state. An `err` line fails
/// immediately; silence past the deadline means the command path is
/// dead (startup dialog/modal) even though the marker appeared.
fn wait_pong(trigger: &Path, result: &Path, timeout: Duration) -> Result<(), String> {
    std::fs::write(trigger, "invoke ping\n")
        .map_err(|e| format!("cannot write e2e ping trigger {}: {e}", trigger.display()))?;
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(content) = std::fs::read_to_string(result) {
            match scan_pong(&content) {
                PongScan::Answered => return Ok(()),
                PongScan::Rejected(line) => {
                    return Err(format!("e2e ping rejected: {line}"));
                }
                PongScan::Pending => {}
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(format!(
        "e2e plugin marked ready but did not answer a no-op ping within {}s — \
         the AEGP idle hook is not draining commands (startup dialog or modal blocking?)",
        timeout.as_secs()
    ))
}

/// Removes the ping result so smoke's offset-0 reads cannot consume
/// it, and *verifies* the channel is clean. A failed or unverifiable
/// delete would let the first smoke command read the stale `ok` as its
/// own response — the run fails instead of handing off dirty state.
fn handoff_to_smoke(result: &Path) -> Result<(), String> {
    match std::fs::remove_file(result) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(format!(
                "cannot clear ping result {}: {e}",
                result.display()
            ));
        }
    }
    match result.try_exists() {
        Ok(false) => Ok(()),
        Ok(true) => Err(format!(
            "ping result {} still exists after cleanup — refusing to \
             hand a contaminated channel to smoke",
            result.display()
        )),
        Err(e) => Err(format!(
            "cannot verify ping result cleanup at {}: {e}",
            result.display()
        )),
    }
}

/// Checks that the ready marker names the expected plugin, build, and
/// already identified host. It does not establish process ownership.
fn wait_ready(
    path: &Path,
    expected_id: &str,
    expected_build: &str,
    expected_pid: u32,
    timeout: Duration,
) -> Result<(), String> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if let Ok(content) = std::fs::read_to_string(path) {
            return match parse_ready(&content) {
                Some((id, _version, _build, _pid)) if id != expected_id => Err(format!(
                    "e2e plugin identity mismatch: expected `{expected_id}`, \
                     ready marker reports `{id}` (wrong plugin or stale build?)"
                )),
                Some((_id, _version, build, _pid)) if build != expected_build => Err(format!(
                    "e2e build mismatch: expected installed build `{expected_build}`, \
                     ready marker reports `{build}` — AE is likely running a stale build"
                )),
                Some((_id, _version, _build, pid)) if pid != expected_pid => Err(format!(
                    "e2e ownership mismatch: expected AE pid {expected_pid}, \
                     but the ready marker reports pid {pid} — refusing to deliver commands"
                )),
                Some(_) => Ok(()),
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
        let path = tmp_dir().join("aepic-e2e.lock");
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
    pid_present(pid).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ae_launch_scopes_trigger_and_removes_legacy_binding() {
        let command =
            ae_launch_command("a/b", "0123456789abcdef", Path::new("/run dir/a_b.trigger"));
        assert!(command.get_args().eq([
            "-g",
            "--env",
            "AE_E2E_TRIGGER_V2_0123456789abcdef_612f62=/run dir/a_b.trigger",
        ]));
        assert!(command
            .get_envs()
            .any(|(key, value)| key == "AE_E2E_TRIGGER" && value.is_none()));
    }

    #[test]
    fn sanitize_keeps_path_safe_chars() {
        assert_eq!(sanitize_id("com.example.my-tool"), "com.example.my-tool");
        assert_eq!(sanitize_id("com exämple/x"), "com_ex_mple_x");
        assert_eq!(sanitize_id("a/b\\c"), "a_b_c");
    }

    #[test]
    fn run_dir_is_unique_per_invocation() {
        let a = fresh_run_dir();
        let b = fresh_run_dir();
        assert_ne!(a, b);
        assert!(a
            .to_string_lossy()
            .contains(&format!("aepic-e2e-run-{}-", std::process::id())));
    }

    #[test]
    fn parse_ready_accepts_marker() {
        assert_eq!(
            parse_ready("ready com.example.p 0.1.0 abc123 4242\n"),
            Some(("com.example.p", "0.1.0", "abc123", 4242))
        );
        // The pre-#98 marker without a host pid is malformed now.
        assert_eq!(parse_ready("ready com.example.p 0.1.0 abc123\n"), None);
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
        std::fs::write(&ready, "ready com.other.plugin 0.1.0 h1 111\n").unwrap();
        let err =
            wait_ready(&ready, "com.example.p", "h1", 111, Duration::from_secs(1)).unwrap_err();
        assert!(err.contains("identity mismatch"), "{err}");
        assert!(err.contains("com.other.plugin"), "{err}");

        std::fs::write(&ready, "garbage line\n").unwrap();
        assert!(wait_ready(&ready, "com.example.p", "h1", 111, Duration::from_secs(1)).is_err());

        std::fs::write(&ready, "ready com.example.p 0.1.0 h1 111\n").unwrap();
        assert!(wait_ready(&ready, "com.example.p", "h1", 111, Duration::from_secs(1)).is_ok());

        // Same plugin id but a different build fingerprint must fail —
        // that is the stale-build case.
        let err = wait_ready(
            &ready,
            "com.example.p",
            "deadbeef",
            111,
            Duration::from_secs(1),
        )
        .unwrap_err();
        assert!(err.contains("build mismatch"), "{err}");

        // A marker from a different host pid must fail — that is the
        // foreign-AE-instance case.
        let err =
            wait_ready(&ready, "com.example.p", "h1", 222, Duration::from_secs(1)).unwrap_err();
        assert!(err.contains("ownership mismatch"), "{err}");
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

    // --- termination-time ownership re-verification --------------------

    fn candidate_without_generation(started: &str) -> AeCandidate {
        AeCandidate {
            pid: 601,
            generation: None,
            expected_exe: PathBuf::from("/Applications/AE.app/Contents/MacOS/After Effects"),
            started: started.to_string(),
            log: PathBuf::from("/nonexistent/run/ae-stderr.log"),
        }
    }

    #[test]
    fn quit_requires_captured_generation() {
        assert_eq!(
            quit_ae(&candidate_without_generation("generation")),
            QuitOutcome::Unconfirmed
        );
    }

    #[test]
    fn requires_exact_executable_path() {
        let ae = candidate_without_generation("generation");
        assert!(ae.matches_executable(Some(Path::new(
            "/Applications/AE.app/Contents/MacOS/After Effects"
        ))));
        assert!(!ae.matches_executable(Some(Path::new(
            "/bin/echo /Applications/AE.app/Contents/MacOS/After Effects"
        ))));
        assert!(!ae.matches_executable(Some(Path::new(
            "/Applications/AE 2027.app/Contents/MacOS/After Effects"
        ))));
        assert!(!ae.matches_executable(None));
    }

    #[test]
    fn pid_snapshot_requires_self_and_valid_records() {
        let own_pid = std::process::id();
        let other_pid = own_pid + 1;
        let snapshot = format!("    {own_pid}\n");
        assert_eq!(pid_in_snapshot(own_pid, &snapshot), Some(true));
        assert_eq!(pid_in_snapshot(other_pid, &snapshot), Some(false));
        assert_eq!(pid_in_snapshot(other_pid, &format!("{other_pid}\n")), None);
        assert_eq!(pid_in_snapshot(own_pid, &format!("{snapshot}bad\n")), None);
        assert_eq!(pid_in_snapshot(2345, &format!("{own_pid}\n234")), None);
        assert_eq!(pid_in_snapshot(own_pid, ""), None);
    }

    #[test]
    fn reverify_never_terminates_unproven_or_reused() {
        let fd = candidate_without_generation("generation");
        assert!(fd.reverify(true, &[601], Some("generation")));
        assert!(!fd.reverify(true, &[601], Some("new generation")));
        assert!(!fd.reverify(true, &[601], None));
        assert!(!fd.reverify(true, &[601], Some("")));
        assert!(!fd.reverify(true, &[601, 700], Some("generation")));
        assert!(!fd.reverify(true, &[700], Some("generation")));
        assert!(!fd.reverify(true, &[], Some("generation")));
        assert!(!fd.reverify(false, &[601], Some("generation")));
        let unstarted_fd = candidate_without_generation("");
        assert!(!unstarted_fd.reverify(true, &[601], Some("")));
    }

    #[test]
    fn quit_does_not_signal_without_stderr_proof() {
        let ae = candidate_without_generation("generation");
        let mut sent = Vec::new();
        let outcome = quit_with(
            || ae.reverify(true, &[], Some("generation")),
            |sig| {
                sent.push(sig.to_owned());
                true
            },
            |_| panic!("must not wait"),
        );
        assert_eq!(outcome, QuitOutcome::Unconfirmed);
        assert!(sent.is_empty());
    }

    #[test]
    fn quit_requires_proof_and_observed_exit() {
        let check = |ownership: &[bool],
                     send_ok: bool,
                     exits: &[bool],
                     expected_signals: &[&str],
                     expected_result: QuitOutcome| {
            let mut ownership = ownership.iter().copied();
            let mut exits = exits.iter().copied();
            let mut sent = Vec::new();
            let result = quit_with(
                || ownership.next().expect("unexpected ownership check"),
                |sig| {
                    sent.push(sig.to_owned());
                    send_ok
                },
                |_| exits.next().expect("unexpected exit wait"),
            );
            assert_eq!(result, expected_result);
            assert_eq!(sent, expected_signals);
            assert!(ownership.next().is_none(), "missing ownership check");
            assert!(exits.next().is_none(), "missing exit wait");
        };

        check(&[false], true, &[], &[], QuitOutcome::Unconfirmed);
        check(
            &[true, false],
            true,
            &[false],
            &["TERM"],
            QuitOutcome::Unconfirmed,
        );
        check(
            &[true],
            true,
            &[true],
            &["TERM"],
            QuitOutcome::GoneAfterTerm,
        );
        check(
            &[true, true],
            true,
            &[false, true],
            &["TERM", "KILL"],
            QuitOutcome::GoneAfterKill,
        );
        check(&[true], false, &[], &["TERM"], QuitOutcome::Unconfirmed);
        check(
            &[true, true],
            true,
            &[false, false],
            &["TERM", "KILL"],
            QuitOutcome::Unconfirmed,
        );
    }

    // --- fd-based ownership proof -------------------------------------

    #[test]
    fn parses_only_writable_stderr_holders() {
        let fields = "p601\nf2\naw\np602\nf3\naw\np603\nf2\nar\np604\nf2\nau\n";
        assert_eq!(parse_stderr_holders(fields).unwrap(), vec![601, 604]);
    }

    #[test]
    fn rejects_incomplete_stderr_holder_lists() {
        assert!(parse_stderr_holders("p601\nf2\naw\np602\nf2\n").is_err());
        assert!(parse_stderr_holders("p601\nf2\naw\npbad\nf2\naw\n").is_err());
        assert!(parse_stderr_holders("p601\nf2\naw").is_err());
    }

    #[test]
    fn pgrep_requires_complete_pid_list() {
        assert_eq!(
            parse_ae_pids(Some(0), b"601\n602\n", b"").unwrap(),
            vec![601, 602]
        );
        assert!(parse_ae_pids(Some(1), b"", b"").unwrap().is_empty());
        assert!(parse_ae_pids(Some(0), b"601\n", b"warning").is_err());
        assert!(parse_ae_pids(Some(1), b"", b"warning").is_err());
        assert!(parse_ae_pids(Some(1), b"601\n", b"").is_err());
        assert!(parse_ae_pids(Some(0), b"", b"").is_err());
        assert!(parse_ae_pids(Some(0), b"601\nbad\n", b"").is_err());
        assert!(parse_ae_pids(Some(0), b"601\n602", b"").is_err());
    }

    #[test]
    fn fd_owned_candidates_requires_fd_holder() {
        // Foreign AE appeared after the idle check: it is in the
        // process list but never holds this run's stderr fd.
        assert_eq!(fd_owned_candidates(&[601], &[601, 602]), vec![601]);
        // No fd holder -> no candidate, however many AEs run.
        assert!(fd_owned_candidates(&[], &[601, 602]).is_empty());
        // A holder outside the AE main process set (helper inheriting
        // stderr) is not an ownership candidate.
        assert!(fd_owned_candidates(&[700], &[601]).is_empty());
        // Two fd-holding AE mains stay ambiguous.
        assert_eq!(fd_owned_candidates(&[601, 602], &[601, 602]).len(), 2);
    }

    // --- InstallGuard ---------------------------------------------------

    fn temp_plugins_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aepic-guard-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("MediaCore")).unwrap();
        dir.join("MediaCore")
    }

    #[test]
    fn install_guard_restores_preexisting_bundle() {
        let plugins = temp_plugins_dir("restore");
        std::fs::create_dir_all(plugins.join("Prev.bundle/Contents")).unwrap();
        std::fs::write(plugins.join("Prev.bundle/Contents/x"), b"old").unwrap();

        let (guard, resolved) = InstallGuard::arm_at("Prev", Some(plugins.clone())).unwrap();
        assert_eq!(resolved, plugins);
        // Original moved aside; destination free for the e2e bundle.
        assert!(!plugins.join("Prev.bundle").exists());
        assert!(plugins.join("Prev.aepic-e2e-backup/Contents/x").exists());

        // Simulate the e2e install, then restore.
        std::fs::create_dir_all(plugins.join("Prev.bundle")).unwrap();
        std::fs::write(plugins.join("Prev.bundle/e2e"), b"new").unwrap();
        guard.restore().unwrap();
        assert!(plugins.join("Prev.bundle/Contents/x").exists());
        assert!(!plugins.join("Prev.bundle/e2e").exists());
        assert!(!plugins.join("Prev.aepic-e2e-backup").exists());
        let _ = std::fs::remove_dir_all(plugins.parent().unwrap());
    }

    #[test]
    fn install_guard_refuses_stale_backup() {
        let plugins = temp_plugins_dir("stale");
        std::fs::create_dir_all(plugins.join("Prev.aepic-e2e-backup")).unwrap();
        let err = InstallGuard::arm_at("Prev", Some(plugins.clone()))
            .map(|_| ())
            .unwrap_err();
        assert!(err.contains("stale e2e backup"), "{err}");
        // Nothing moved: the pre-existing bundle is untouched.
        assert!(plugins.join("Prev.aepic-e2e-backup").exists());
        let _ = std::fs::remove_dir_all(plugins.parent().unwrap());
    }

    #[test]
    fn install_guard_removes_empty_dest_on_restore() {
        let plugins = temp_plugins_dir("empty");
        std::fs::create_dir_all(plugins.join("Prev.bundle")).unwrap();
        std::fs::write(plugins.join("Prev.bundle/marker"), b"old").unwrap();
        let (guard, _) = InstallGuard::arm_at("Prev", Some(plugins.clone())).unwrap();
        // E2e bundle was never installed (launch failed): dest absent.
        guard.restore().unwrap();
        assert!(plugins.join("Prev.bundle/marker").exists());
        assert!(!plugins.join("Prev.aepic-e2e-backup").exists());
        let _ = std::fs::remove_dir_all(plugins.parent().unwrap());
    }

    // --- diagnostics preservation -------------------------------------

    #[test]
    fn preserve_run_dir_keeps_diagnostics() {
        let dir = std::env::temp_dir().join(format!("aepic-preserve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("result.txt"), b"FAIL").unwrap();
        let dest = preserve_run_dir(&dir).unwrap();
        assert!(dest.join("result.txt").exists());
        assert!(!dir.exists());
        let _ = std::fs::remove_dir_all(&dest);
    }

    // --- ping boundary + smoke handoff ---------------------------------

    #[test]
    fn scan_pong_requires_terminated_line() {
        use PongScan::*;
        // Complete ok line -> answered.
        assert!(matches!(scan_pong("ok {\"pong\":true}\n"), Answered));
        assert!(matches!(scan_pong("ok\n"), Answered));
        // Extra lines around the answer do not matter.
        assert!(matches!(scan_pong("noise\nok x\nmore\n"), Answered));
        // A split write — `ok` without its newline — is NOT an answer.
        assert!(matches!(scan_pong("ok"), Pending));
        assert!(matches!(scan_pong("ok {\"pong\":"), Pending));
        assert!(matches!(scan_pong("ok {\"pong\":true}"), Pending));
        // A terminated ok followed by an unterminated tail still counts.
        assert!(matches!(scan_pong("ok\npartial"), Answered));
        // Complete err line -> rejected with its content.
        match scan_pong("err no executor\n") {
            Rejected(line) => assert_eq!(line, "err no executor"),
            _ => panic!("expected rejection"),
        }
        // Unterminated err is still in flight -> pending, not rejected.
        assert!(matches!(scan_pong("err no exec"), Pending));
        // Irrelevant complete lines are skipped.
        assert!(matches!(scan_pong("hello\n"), Pending));
    }

    #[test]
    fn wait_pong_rejects_unterminated_ok() {
        let dir = std::env::temp_dir().join(format!("aepic-pong-partial-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let trigger = dir.join("x.trigger");
        let result = dir.join("x.trigger.result");
        // Simulate a split write: `ok` arrived without its newline and
        // never completes. The ping must time out, not accept it.
        std::fs::write(&result, "ok {\"pong\":true}").unwrap();
        let err = wait_pong(&trigger, &result, Duration::from_millis(400)).unwrap_err();
        assert!(err.contains("did not answer"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wait_pong_completes_split_write() {
        let dir = std::env::temp_dir().join(format!("aepic-pong-split-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let trigger = dir.join("x.trigger");
        let result = dir.join("x.trigger.result");
        // Plugin-side simulation: answer only after the trigger appears,
        // and write the response in two pieces (split write).
        let writer_trigger = trigger.clone();
        let writer_result = result.clone();
        std::thread::spawn(move || {
            for _ in 0..100 {
                if writer_trigger.exists() {
                    std::fs::write(&writer_result, "ok {\"pong\":").unwrap();
                    std::thread::sleep(Duration::from_millis(150));
                    let mut f = std::fs::OpenOptions::new()
                        .append(true)
                        .open(&writer_result)
                        .unwrap();
                    use std::io::Write;
                    // completes to `ok {"pong":true}\n`
                    writeln!(f, "true}}").unwrap();
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        assert!(wait_pong(&trigger, &result, Duration::from_secs(10)).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ping_then_handoff_leaves_clean_channel() {
        // End-to-end handoff: trigger -> plugin-style answer -> verified
        // cleanup -> result channel empty for smoke's offset-0 read.
        let dir = std::env::temp_dir().join(format!("aepic-handoff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let trigger = dir.join("x.trigger");
        let result = result_path(&trigger);
        let wt = trigger.clone();
        let wr = result.clone();
        std::thread::spawn(move || {
            for _ in 0..200 {
                if wt.exists() {
                    std::fs::write(&wr, "ok {\"pong\":true}\n").unwrap();
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        wait_pong(&trigger, &result, Duration::from_secs(10)).unwrap();
        handoff_to_smoke(&result).unwrap();
        assert!(!result.exists());
        // smoke's first read sees an absent file, not the ping's ok.
        assert!(std::fs::read_to_string(&result).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn handoff_fails_when_result_cannot_be_removed() {
        let dir = std::env::temp_dir().join(format!("aepic-handoff-fail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A directory at the result path cannot be removed as a file.
        let result = dir.join("x.trigger.result");
        std::fs::create_dir_all(&result).unwrap();
        let err = handoff_to_smoke(&result).unwrap_err();
        assert!(err.contains("cannot clear ping result"), "{err}");
        // Missing file is a clean handoff (plugin never answered).
        let missing = dir.join("absent.trigger.result");
        assert!(handoff_to_smoke(&missing).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ready_timeout_is_finite_on_bad_input() {
        // Env override parsing is exercised indirectly: invalid values
        // must fall back to the finite default, never unbounded.
        std::env::set_var("AE_E2E_READY_TIMEOUT", "not-a-number");
        assert_eq!(ready_timeout(), READY_TIMEOUT);
        std::env::set_var("AE_E2E_READY_TIMEOUT", "0");
        assert_eq!(ready_timeout(), READY_TIMEOUT);
        std::env::set_var("AE_E2E_READY_TIMEOUT", "45");
        assert_eq!(ready_timeout(), Duration::from_secs(45));
        std::env::remove_var("AE_E2E_READY_TIMEOUT");
        assert_eq!(ready_timeout(), READY_TIMEOUT);
    }
}
