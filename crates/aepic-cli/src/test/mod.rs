//! `aepic test --unit | --e2e` — verification entry points.
//!
//! `--unit` runs `cargo test` (the build.rs TS pipeline is part of the
//! build, so typecheck + stub generation are covered). `--e2e` builds
//! with the `e2e` feature, installs the bundle, launches After Effects
//! requesting background placement (`open -g`), then runs the
//! project's `tests/smoke.mjs` protocol assertions.
//!
//! Session safety contract:
//! - one `aepic test --e2e` per user at a time via a persistent lock
//!   file in the Darwin user temp directory, independent of `TMPDIR`;
//!   do not run older CLI versions in parallel;
//! - an already-running After Effects is refused before install: the
//!   run launches its own disposable instance, and the running check
//!   fails closed on any `pgrep` error;
//! - the protocol channel is run-scoped
//!   (`$TMPDIR/aepic-e2e-run-<run>/<plugin>.trigger`) and is granted
//!   to the AE launch via `AE_E2E_TRIGGER_V3_<build>_<hex UTF-8 plugin id>`
//!   in `open --env`. The CLI grants the channel to the verified AE
//!   generation via a run-local `.owner` record and revokes it before
//!   cleanup. Panels without their matching binding stay inert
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
//!   Cleanup also restores any pre-existing
//!   same-named bundle in the shared plugins directory;
//! - the plugin-side `session_begin` invoker refuses to run against a
//!   project that already has content, so user work is never modified.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use aepic_build::bundle;
use aepic_core::harness::host_binding;

use crate::placement::InstallGuard;
use crate::process_generation::Generation;
use crate::project::ProjectConfig;

mod app_states;
mod child;
mod crash_evidence;
mod modal;
mod ready;
mod session_lock;
use ready::wait_ready;

const USAGE: &str = "\
Usage: aepic test [--unit | --e2e]

  (no flags)  same as --unit: cargo test, no AE required
  --unit      cargo test (includes the TS pipeline via build.rs)
  --e2e       build+install an e2e plugin, launch AE, run tests/smoke.mjs

Environment:
  AE_E2E_READY_TIMEOUT  seconds to wait for the e2e plugin ready marker
                        (default 120; startup dialogs surface as a
                        timeout, not an extended wait)

E2E exit codes: 0 requires smoke, placement restore, and a proven
clean AE exit (quit request delivered to the verified generation,
disappearance within grace, and a quiet 10s crash-artifact watch);
2 means smoke passed but the exit stayed unproven (quit request or
TERM disappearance only); 1 is failure, KILL, or unconfirmed exit.
Invalid arguments also return 2 and print usage, without running E2E.

Startup modals: before launch and while waiting, the run sweeps
UserNotificationCenter for After Effects alerts and dismisses their
OK buttons (best effort; other apps' notifications are untouched),
and watches the AE stderr log for CFUserNotificationDisplayAlert.
Actions are recorded in <run>/modal-watch.log.
";

/// How long to wait for AE launch + plugin load + panel creation.
const READY_TIMEOUT: Duration = Duration::from_secs(120);
/// How long to wait for the idle-hook command path to answer a no-op
/// ping after the ready marker appears.
const PING_TIMEOUT: Duration = Duration::from_secs(30);
/// How long to wait for the launched AE main process to appear.
const AE_PID_TIMEOUT: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const OPEN_TIMEOUT: Duration = Duration::from_secs(30);
const SMOKE_BUDGET: Duration = Duration::from_secs(300);
const CLEANUP_BUDGET: Duration = Duration::from_secs(60);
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
    let _lock = match session_lock::acquire(&tmp_dir()) {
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
    if let Err(e) = require_idle_ae(Instant::now() + PROBE_TIMEOUT) {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }

    // 1b. Sweep stale `AppStates` records before launch. With no AE
    //     running every recorded session is dead, and each surviving
    //     entry re-arms the BirthPrefs crash-repair modal on startup —
    //     the loop that repeatedly blocked this command. Best-effort:
    //     an unreadable census or registry skips the sweep rather than
    //     touching prefs it cannot prove stale.
    match ae_pids(Instant::now() + PROBE_TIMEOUT) {
        Ok(pids) => {
            let live: std::collections::BTreeSet<u32> = pids.into_iter().collect();
            match app_states::sweep_stale(&live, Instant::now() + PROBE_TIMEOUT) {
                Ok(app_states::Edit::Edited(n)) => {
                    eprintln!("e2e: swept {n} stale AE AppStates record(s)")
                }
                Ok(app_states::Edit::Absent) => {}
                Err(e) => eprintln!("e2e: AppStates sweep skipped: {e}"),
            }
        }
        Err(e) => eprintln!("e2e: AppStates sweep skipped: AE census unreadable: {e}"),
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
    let ready_budget = ready_timeout();
    let work =
        ready_budget.checked_add(AE_PID_TIMEOUT + PING_TIMEOUT + SMOKE_BUDGET + OPEN_TIMEOUT);
    let Some(until) = work
        .and_then(|budget| Instant::now().checked_add(budget))
        .filter(|until| until.checked_add(CLEANUP_BUDGET).is_some())
    else {
        eprintln!("error: E2E work deadline overflow");
        return ExitCode::FAILURE;
    };
    let run_dir = fresh_run_dir();
    if let Err(e) = create_run_dir(&run_dir) {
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
    // failure preserves) the run directory.
    let mut session = E2eSession {
        run_dir,
        ae: None,
        install: None,
        until,
        launch_attempted: false,
        placement_failed_to_arm: false,
        smoke: "not started",
        grant: None,
    };

    // A panic inside the session (plugin install, process spawn edge)
    // must not skip cleanup: unwind still runs `finish` so the plugin
    // placement, proven AE processes, and run directory are handled
    // before the panic propagates.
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
            ready_budget,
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
    ready_budget: Duration,
) -> bool {
    let until = session.until;
    let Some(plugins_dir) = cfg
        .ae_plugins_dir
        .clone()
        .or_else(bundle::default_plugins_dir)
    else {
        record_work_error(
            &session.run_dir,
            "no home directory for default plug-in path",
        );
        return true;
    };
    let guard = match InstallGuard::arm_at(&cfg.plugin_name, &plugins_dir, move || {
        require_idle_ae(until)
    }) {
        Ok(guard) => guard,
        Err(e) => {
            session.placement_failed_to_arm = true;
            record_work_error(&session.run_dir, &e);
            return true;
        }
    };
    let guard = session.install.insert(guard);
    let expected_build = match guard.install(bundle_path, &cfg.crate_name.replace('-', "_")) {
        Ok(bytes) => format!("{:016x}", aepic_core::harness::fnv1a64(&bytes)),
        Err(e) => {
            record_work_error(&session.run_dir, &e);
            return true;
        }
    };

    // Publication checks do not cover another AE starting before launch.
    if let Err(e) = require_idle_ae(until) {
        record_work_error(&session.run_dir, &e);
        return true;
    }

    // Pending AE notification alerts block the next launch's main
    // thread (`CFUserNotificationDisplayAlert`); sweep once now and
    // keep watching the run's stderr log for the alert line.
    modal::start(log_path.to_path_buf(), session.run_dir.clone(), until);

    // Launch requesting background placement (`open -g` does not
    // guarantee no focus steal). `--env` grants the run channel;
    // `--stderr` captures AE's own diagnostics AND binds ownership —
    // only this launch's process inherits that file descriptor.
    // Phase timings below distinguish "AE still launching", "a startup
    // dialog is blocking the idle hook", and "the command path is dead
    // after the marker appeared" — a real-AE failure mode the single
    // ready budget could not tell apart.
    let launched = Instant::now();
    println!("launching {} (background requested)", ae_app.display());
    session.launch_attempted = true;
    let launch = child::status(
        ae_launch_command(&cfg.id, &expected_build, trigger)
            .arg("--stderr")
            .arg(log_path)
            .arg(ae_app),
        phase_until(until, OPEN_TIMEOUT),
    );
    match launch {
        Ok(status) if status.success() => {}
        Ok(status) => {
            record_work_error(
                &session.run_dir,
                &format!("After Effects launcher returned {status}"),
            );
            return true;
        }
        Err(e) => {
            record_work_error(&session.run_dir, &format!("After Effects launcher: {e}"));
            return true;
        }
    }

    let pid_until = phase_until(until, AE_PID_TIMEOUT);
    let pid = match wait_fd_owned(log_path, pid_until) {
        Ok(Some(pid)) => pid,
        Ok(None) => {
            record_work_error(
                &session.run_dir,
                "cannot prove AE ownership via writable stderr; refusing delivery and termination",
            );
            return true;
        }
        Err(e) => {
            record_work_error(&session.run_dir, &e);
            return true;
        }
    };
    let candidate = AeCandidate::new(pid, log_path, ae_app, pid_until);
    if !candidate.still_owned(pid_until) {
        record_work_error(
            &session.run_dir,
            "could not verify initial AE ownership; refusing delivery and termination",
        );
        return true;
    }
    let ae = session.ae.insert(candidate);
    eprintln!(
        "e2e: AE candidate pid {pid} observed via stderr fd ({:.1}s after launch)",
        launched.elapsed().as_secs_f64()
    );
    let Some(generation) = ae.generation else {
        return true;
    };
    let key = aepic_core::harness::trigger_env_key(&cfg.id, &expected_build);
    let grant = match host_binding::grant_until(trigger, &key, generation.words(), until) {
        Ok(grant) => grant,
        Err(e) => {
            record_work_error(
                &session.run_dir,
                &format!("cannot grant E2E channel at {}: {e}", trigger.display()),
            );
            return true;
        }
    };
    session.grant = Some(grant);
    let ready_until = phase_until(until, ready_budget);
    if let Err(e) = wait_ready(ready, &cfg.id, &expected_build, pid, remaining(ready_until)) {
        record_work_error(
            &session.run_dir,
            &format!("{}\n{}", e, stderr_tail_context(log_path)),
        );
        return true;
    }
    if Instant::now() >= ready_until {
        record_work_error(
            &session.run_dir,
            &format!(
                "E2E ready deadline expired\n{}",
                stderr_tail_context(log_path)
            ),
        );
        return true;
    }
    eprintln!(
        "e2e: plugin ready ({:.1}s after launch)",
        launched.elapsed().as_secs_f64()
    );

    // The ready marker only proves the panel's timer fired. A no-op
    // ping through the trigger proves the AEGP idle-hook command path
    // actually drains commands before smoke starts mutating anything.
    let ping_until = phase_until(until, PING_TIMEOUT);
    if !ae.still_owned(ping_until) {
        record_work_error(
            &session.run_dir,
            "could not verify AE ownership before idle ping",
        );
        return true;
    }
    match crate::idle_probe::start_smoke(
        trigger,
        result,
        remaining(ping_until),
        || ae.still_owned(ping_until),
        || {
            eprintln!(
                "e2e: idle command path verified ({:.1}s after launch)",
                launched.elapsed().as_secs_f64()
            );
            if Instant::now() >= ping_until {
                record_work_error(&session.run_dir, "E2E ping handoff deadline expired");
                return false;
            }
            match run_smoke(cfg, trigger, until) {
                Ok(()) => {
                    session.smoke = "passed";
                    true
                }
                Err(e) => {
                    session.smoke = "failed";
                    record_work_error(&session.run_dir, &e);
                    false
                }
            }
        },
    ) {
        Ok(passed) => !passed,
        Err(e) => {
            record_work_error(
                &session.run_dir,
                &format!("{}\n{}", e, stderr_tail_context(log_path)),
            );
            true
        }
    }
}

/// Last lines of the run's AE stderr log appended to timeout errors —
/// a `CFUserNotificationDisplayAlert` or BirthPrefs stall is visible
/// there long before the generic "startup dialog" hint.
fn stderr_tail_context(log: &Path) -> String {
    let Ok(text) = std::fs::read_to_string(log) else {
        return String::new();
    };
    let tail: Vec<&str> = text.lines().rev().take(8).collect();
    if tail.is_empty() {
        return String::new();
    }
    let mut out = String::from("       ae-stderr.log tail:");
    for line in tail.into_iter().rev() {
        out.push_str("\n         ");
        out.push_str(line);
    }
    out
}

fn remaining(until: Instant) -> Duration {
    until.saturating_duration_since(Instant::now())
}

fn record_work_error(run_dir: &Path, error: &str) {
    eprintln!("error: {error}");
    if let Err(e) = std::fs::write(run_dir.join("cli-error.txt"), error) {
        eprintln!("error: could not retain CLI diagnostic: {e}");
    }
}

fn phase_until(until: Instant, budget: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(budget)
        .map_or(until, |limit| limit.min(until))
}

fn ae_launch_command(id: &str, build: &str, trigger: &Path) -> Command {
    let key = aepic_core::harness::trigger_env_key(id, build);
    let mut binding = std::ffi::OsString::from(format!("{key}="));
    binding.push(trigger);
    let mut command = Command::new("open");
    command.env_remove("AE_E2E_TRIGGER");
    command.env_remove("AE_E2E_DEADLINE_NS");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("AE_E2E_TRIGGER_") {
            command.env_remove(name);
        }
    }
    command.args(["-g", "--env"]).arg(binding);
    command
}

#[cfg(target_os = "macos")]
fn node_deadline(until: Instant) -> Result<u64, String> {
    const CLOCK_MONOTONIC_RAW: i32 = 4;
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock: i32) -> u64;
    }
    // SAFETY: This Darwin clock matches supported libuv hrtime and includes suspend.
    let now = unsafe { clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) };
    let ns = u64::try_from(remaining(until).as_nanos()).map_err(|_| "Node deadline overflow")?;
    now.checked_add(ns)
        .filter(|_| now != 0 && ns != 0)
        .ok_or_else(|| "Node deadline invalid or elapsed".into())
}

#[cfg(not(target_os = "macos"))]
fn node_deadline(_: Instant) -> Result<u64, String> {
    Err("E2E smoke deadlines are only supported on macOS".into())
}

/// Runs the project's `tests/smoke.mjs` protocol assertions.
fn run_smoke(cfg: &ProjectConfig, trigger: &Path, until: Instant) -> Result<(), String> {
    let script = cfg.dir.join("tests/smoke.mjs");
    if !script.is_file() {
        return Err(format!("{} not found", script.display()));
    }
    let deadline = node_deadline(until)?;
    match child::status(
        Command::new("node")
            .arg(&script)
            .arg(&cfg.dir)
            .env("AE_E2E_TRIGGER", trigger)
            .env("AE_E2E_DEADLINE_NS", deadline.to_string()),
        until,
    ) {
        Ok(s) if s.success() && Instant::now() < until => Ok(()),
        Ok(s) if s.success() => Err("smoke passed after the work deadline".into()),
        Ok(s) => Err(format!("smoke returned {s}")),
        Err(e) => Err(format!("smoke process: {e}")),
    }
}

/// An AE candidate observed with this run's log as writable stderr.
/// Command delivery and signaling require fresh observations.
struct AeCandidate {
    pid: u32,
    generation: Option<Generation>,
    /// The `.app` bundle this instance was launched from — the target
    /// of the graceful quit Apple Event.
    app: PathBuf,
    expected_exe: PathBuf,
    /// `ps -o lstart` captured at confirmation; a reused pid reports a
    /// different start time and fails re-verification.
    started: String,
    /// `NSRunningApplication.launchDate` captured at confirmation,
    /// embedded in the quit script so a same-bundle pid reuse (an
    /// instant relaunch of the same `.app`) is refused at delivery —
    /// bundle and executable paths alone cannot tell the generations
    /// apart.
    launch_epoch: Option<f64>,
    log: PathBuf,
    ownership_lost: Cell<bool>,
}

impl AeCandidate {
    fn new(pid: u32, log: &Path, ae_app: &Path, until: Instant) -> Self {
        Self {
            pid,
            generation: Generation::capture(pid),
            app: ae_app.to_path_buf(),
            expected_exe: ae_app.join("Contents/MacOS/After Effects"),
            started: process_started(pid, until).unwrap_or_default(),
            launch_epoch: ae_launch_epoch(pid, until),
            log: log.to_path_buf(),
            ownership_lost: Cell::new(false),
        }
    }

    /// Rechecks ownership before command delivery or signaling.
    fn still_owned(&self, until: Instant) -> bool {
        if self.ownership_lost.get() {
            return false;
        }
        let owned = self.verify_owner(until);
        self.ownership_lost.set(!owned);
        owned
    }

    fn verify_owner(&self, until: Instant) -> bool {
        let Some(generation) = self.generation else {
            return false;
        };
        let mains = match ae_pids(until) {
            Ok(mains) => mains,
            Err(e) => {
                eprintln!("error: ownership process list: {e}");
                return false;
            }
        };
        let in_ae = mains.contains(&self.pid);
        if !in_ae {
            return false;
        }
        let holders = match stderr_holders(&self.log, until) {
            Ok(holders) => fd_owned_candidates(&holders, &mains),
            Err(e) => {
                eprintln!("error: ownership stderr holders: {e}");
                return false;
            }
        };
        if !self.matches_executable(process_executable(self.pid, until).as_deref()) {
            return false;
        }
        let started_now = process_started(self.pid, until);
        self.reverify(in_ae, &holders, started_now.as_deref())
            && Generation::capture(self.pid) == Some(generation)
            && Instant::now() < until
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

fn ps(args: &[&str], until: Instant) -> Option<std::process::Output> {
    match child::output(
        Command::new("ps").args(args),
        phase_until(until, PROBE_TIMEOUT),
    ) {
        Ok(out) => Some(out),
        Err(e) => {
            eprintln!("error: {e}");
            None
        }
    }
}

fn process_executable(pid: u32, until: Instant) -> Option<PathBuf> {
    let out = ps(&["-ww", "-p", &pid.to_string(), "-o", "comm="], until)?;
    if !out.status.success() || !out.stdout.ends_with(b"\n") || !out.stderr.is_empty() {
        return None;
    }
    let name = std::str::from_utf8(&out.stdout).ok()?.trim();
    (!name.is_empty()).then(|| PathBuf::from(name))
}

/// Start time of `pid` (`ps -o lstart=`), used to detect PID reuse.
fn process_started(pid: u32, until: Instant) -> Option<String> {
    let out = ps(&["-o", "lstart=", "-p", &pid.to_string()], until)?;
    if !out.status.success() || !out.stdout.ends_with(b"\n") || !out.stderr.is_empty() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// `NSRunningApplication.launchDate` of `pid` as epoch seconds —
/// the in-script half of the quit binding: the delivery script
/// re-reads the same property at send time, so a pid reused by a
/// relaunch of the *same* `.app` (identical bundle and executable
/// paths) is still refused.
#[cfg(target_os = "macos")]
fn ae_launch_epoch(pid: u32, until: Instant) -> Option<f64> {
    let script = format!(
        "ObjC.import('AppKit');\
         var r = $.NSRunningApplication.runningApplicationWithProcessIdentifier({pid});\
         (r.isNil() || r.launchDate.isNil()) ? '' : r.launchDate.timeIntervalSince1970"
    );
    let out = child::output(
        Command::new("osascript").args(["-l", "JavaScript", "-e", &script]),
        phase_until(until, PROBE_TIMEOUT),
    )
    .ok()?;
    if !out.status.success() || !out.stdout.ends_with(b"\n") || !out.stderr.is_empty() {
        return None;
    }
    let epoch: f64 = std::str::from_utf8(&out.stdout).ok()?.trim().parse().ok()?;
    epoch.is_finite().then_some(epoch)
}

#[cfg(not(target_os = "macos"))]
fn ae_launch_epoch(_: u32, _: Instant) -> Option<f64> {
    None
}

/// PIDs with `path` open for writing on stderr. Partial `lsof` results
/// and diagnostics are errors; exit 1 with no output means no match.
fn stderr_holders(path: &Path, until: Instant) -> Result<Vec<u32>, String> {
    if !path
        .try_exists()
        .map_err(|e| format!("could not check for the run stderr log: {e}"))?
    {
        return Ok(Vec::new());
    }
    let out = child::output(
        Command::new("lsof")
            .args(["-a", "-d", "2", "-Fpfa", "--"])
            .arg(path),
        phase_until(until, PROBE_TIMEOUT),
    )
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
fn wait_fd_owned(log: &Path, until: Instant) -> Result<Option<u32>, String> {
    while Instant::now() < until {
        let owned = fd_owned_candidates(&stderr_holders(log, until)?, &ae_pids(until)?);
        if Instant::now() >= until {
            break;
        }
        match owned.len() {
            1 => return Ok(Some(owned[0])),
            n if n > 1 => {
                return Err(format!(
                    "multiple AE processes hold the run stderr log {owned:?} — \
                     ownership is ambiguous"
                ));
            }
            _ => {}
        }
        std::thread::sleep(remaining(until).min(Duration::from_millis(500)));
    }
    Ok(None)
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

/// Coarse AE candidates for idle refusal and stderr-holder ambiguity.
/// `pgrep -f` searches the full command line, so a match alone does not
/// identify an executable. Exit 0 means matches; 1 means no matches.
fn ae_pids(until: Instant) -> Result<Vec<u32>, String> {
    let out = child::output(
        Command::new("pgrep").args(["-f", r"/Contents/MacOS/After Effects( |$)"]),
        phase_until(until, PROBE_TIMEOUT),
    )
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

/// Checks whether the PID is present in a complete process snapshot.
fn pid_present(pid: u32, until: Instant) -> Option<bool> {
    let out = ps(&["-ax", "-o", "pid="], until)?;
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

fn wait_pid_exit(pid: u32, until: Instant) -> Option<bool> {
    while Instant::now() < until {
        if !pid_present(pid, until)? {
            return (Instant::now() < until).then_some(true);
        }
        std::thread::sleep(remaining(until).min(Duration::from_millis(250)));
    }
    Some(false)
}

fn signal_ae(ae: &AeCandidate, sig: &str, until: Instant) -> bool {
    let number = match sig {
        "TERM" => 15,
        "KILL" => 9,
        _ => return false,
    };
    Instant::now() < until
        && ae
            .generation
            .is_some_and(|generation| generation.signal(number))
}

/// The AE main-process list contains exactly this run's candidate —
/// the precondition for addressing a bundle-level Apple Event without
/// risk of resolving to a sibling instance.
fn single_ae_instance(ae: &AeCandidate, until: Instant) -> bool {
    matches!(ae_pids(until), Ok(pids) if pids == [ae.pid])
}

/// One OS-mediated polite quit request addressed to the verified
/// process generation, not a bundle name: JXA resolves
/// `NSRunningApplication` by pid and re-checks the bundle,
/// executable, and launch date inside the same script that calls
/// `terminate()`, so a pid reused by a different install — or by an
/// instant relaunch of the same `.app`, which shares bundle and
/// executable paths — is refused at delivery rather than resolved
/// by name. Sent at most once per run — a stalled quit (modal
/// prompt, slow teardown) escalates to signals instead of being
/// re-requested. AE may still raise its own dialogs; nothing here
/// confirms them, and a sent request plus observed disappearance is
/// never proof of a normal exit.
fn request_graceful_quit(ae: &AeCandidate, until: Instant) -> bool {
    let Some(epoch) = ae.launch_epoch else {
        return false;
    };
    let script = quit_request_script(ae.pid, &ae.app, &ae.expected_exe, epoch);
    Instant::now() < until
        && child::output(
            Command::new("osascript").args(["-l", "JavaScript", "-e", &script]),
            phase_until(until, PROBE_TIMEOUT),
        )
        .map(|out| out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "sent")
        .unwrap_or(false)
}

/// The delivery script binds the quit request to the verified
/// generation at send time: it resolves the recorded pid, then
/// requires the running app's bundle, executable, and launch date
/// to equal the recorded values before calling `terminate()`. A
/// reused pid — on another install or on a relaunch of the same
/// `.app` — is refused inside the script, closing the gap between
/// the Rust-side ownership check and the Apple Event delivery.
fn quit_request_script(pid: u32, bundle: &Path, exe: &Path, launch_epoch: f64) -> String {
    let js = |p: &Path| {
        p.to_string_lossy()
            .replace('\\', "\\\\")
            .replace('\'', "\\'")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
    };
    format!(
        "ObjC.import('AppKit');\
         var r = $.NSRunningApplication.runningApplicationWithProcessIdentifier({pid});\
         if (r.isNil()) {{ 'refused' }} else {{\
         var b = r.bundleURL, e = r.executableURL, d = r.launchDate;\
         if (b.isNil() || e.isNil() || d.isNil()) {{ 'refused' }} else {{\
         (b.path.js == '{}' && e.path.js == '{}' && Math.abs(d.timeIntervalSince1970 - {launch_epoch}) < 0.001)\
         ? (r.terminate() ? 'sent' : 'refused') : 'refused';\
         }} }}",
        js(bundle),
        js(exe)
    )
}

/// Requests a graceful quit first, then `SIGTERM`/`SIGKILL` escalation.
/// The quit request is sent only while ownership and the single-instance
/// census both hold and is addressed to the verified pid, bundle,
/// executable, and launch date inside the delivery script itself;
/// it is sent exactly once. Every signal still requires fresh
/// ownership proof, and an uncertain exit observation never
/// escalates. Disappearance after a quit request proves only
/// disappearance — `CleanExit` additionally requires the crash-artifact
/// watch to come back quiet, and anything less stays unproven.
fn quit_ae(ae: &AeCandidate, until: Instant) -> QuitOutcome {
    // The crash-evidence baseline must precede the quit request: an
    // artifact written during teardown is what the watch looks for.
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let baseline = home.as_deref().and_then(crash_evidence::snapshot);
    let outcome = quit_with(
        || ae.still_owned(until),
        || single_ae_instance(ae, until),
        || request_graceful_quit(ae, until),
        |sig| signal_ae(ae, sig, until),
        |timeout| wait_pid_exit(ae.pid, phase_until(until, timeout)),
    );
    if outcome == QuitOutcome::GoneAfterQuitRequest {
        let proven = home
            .as_deref()
            .zip(baseline.as_ref())
            .is_some_and(|(home, baseline)| crash_evidence::observe_clean(home, baseline, until));
        return if proven {
            QuitOutcome::CleanExit
        } else {
            QuitOutcome::GoneAfterQuitRequest
        };
    }
    outcome
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuitOutcome {
    /// Exited after the graceful quit Apple Event was accepted, before
    /// any signal, with the post-exit crash-artifact watch quiet — the
    /// only outcome that proves a normal termination.
    CleanExit,
    /// Exited after the graceful quit Apple Event was accepted,
    /// before any signal — disappearance only, exit reason unproven.
    GoneAfterQuitRequest,
    GoneAfterTerm,
    GoneAfterKill,
    Unconfirmed,
}

#[allow(clippy::too_many_arguments)]
fn quit_with(
    mut owned: impl FnMut() -> bool,
    mut single: impl FnMut() -> bool,
    mut graceful: impl FnMut() -> bool,
    mut signal: impl FnMut(&str) -> bool,
    mut exited: impl FnMut(Duration) -> Option<bool>,
) -> QuitOutcome {
    if owned() && single() && graceful() {
        match exited(QUIT_GRACE) {
            Some(true) => return QuitOutcome::GoneAfterQuitRequest,
            None => return QuitOutcome::Unconfirmed,
            Some(false) => {}
        }
    }
    for (sig, timeout, outcome) in [
        ("TERM", QUIT_GRACE, QuitOutcome::GoneAfterTerm),
        ("KILL", QUIT_FORCE_WAIT, QuitOutcome::GoneAfterKill),
    ] {
        if !owned() || !signal(sig) {
            return QuitOutcome::Unconfirmed;
        }
        match exited(timeout) {
            Some(true) => return outcome,
            None => return QuitOutcome::Unconfirmed,
            Some(false) => {}
        }
    }
    QuitOutcome::Unconfirmed
}

/// Everything a launched e2e AE instance touched, owned by one guard.
/// `finish` runs on every exit path — smoke success, smoke failure,
/// ready timeout, launch failure — and returns the run's exit code:
/// cleanup failures (AE that would not quit, plugin placement that
/// could not be restored, run dir) turn even a smoke pass
/// into a failure rather than being warned away.
struct E2eSession {
    run_dir: PathBuf,
    ae: Option<AeCandidate>,
    install: Option<InstallGuard>,
    until: Instant,
    launch_attempted: bool,
    placement_failed_to_arm: bool,
    smoke: &'static str,
    grant: Option<host_binding::Grant>,
}

fn completion_code(failed: bool, quit: Option<QuitOutcome>) -> ExitCode {
    match (failed, quit) {
        // `0` requires a proven normal termination: the quit request
        // was delivered to the verified generation, the process
        // disappeared within grace, and the crash-artifact watch stayed
        // quiet. Every weaker observation takes the non-success tier.
        (false, None) => ExitCode::SUCCESS,
        (false, Some(QuitOutcome::CleanExit)) => ExitCode::SUCCESS,
        (false, Some(QuitOutcome::GoneAfterQuitRequest | QuitOutcome::GoneAfterTerm)) => {
            ExitCode::from(2)
        }
        _ => ExitCode::FAILURE,
    }
}

impl E2eSession {
    /// Returns failure if the test run or any of its cleanup failed.
    fn finish(mut self, failed: bool) -> ExitCode {
        let start = Instant::now();
        let until = start.min(self.until) + CLEANUP_BUDGET;
        let failed = failed || start >= self.until;
        let mut errors: Vec<String> = Vec::new();
        if let Some(grant) = self.grant.take() {
            if let Err(e) = grant.revoke() {
                errors.push(format!("cannot revoke E2E channel: {e}"));
            }
        }

        let launch = match (&self.ae, self.launch_attempted) {
            (Some(_), _) => "ownership verified at launch",
            (None, true) => "attempted; ownership unknown",
            (None, false) => "not attempted",
        };
        let quit = if self.launch_attempted {
            Some(match &self.ae {
                Some(ae) if errors.is_empty() => quit_ae(ae, until),
                _ => QuitOutcome::Unconfirmed,
            })
        } else {
            None
        };
        let quit_label = match quit {
            None => "not needed",
            Some(QuitOutcome::CleanExit) => "clean exit proven",
            Some(QuitOutcome::GoneAfterQuitRequest) => {
                "gone after quit request; exit reason unproven"
            }
            Some(QuitOutcome::GoneAfterTerm) => "gone after TERM; clean shutdown not verified",
            Some(QuitOutcome::GoneAfterKill) => "gone after KILL",
            Some(QuitOutcome::Unconfirmed) => "unconfirmed",
        };

        // Once the run's AE is proven gone, scrub the `AppStates`
        // entries it wrote — the same post-terminate hygiene ae-a8n
        // applies (#466). A surviving record re-arms the BirthPrefs
        // crash-repair modal on the next launch. Best-effort like
        // upstream: the outcome is reported, never a cleanup failure.
        let appstates = match (&self.ae, quit) {
            (Some(ae), Some(outcome)) if outcome != QuitOutcome::Unconfirmed => {
                match app_states::scrub_pid(ae.pid, until) {
                    Ok(app_states::Edit::Edited(n)) => format!("scrubbed {n} record(s)"),
                    Ok(app_states::Edit::Absent) => "absent".to_string(),
                    Err(e) => format!("failed: {e}"),
                }
            }
            _ => "not needed".to_string(),
        };

        let restoration = if let Some(guard) = self.install.take() {
            if let Err(e) = guard.restore() {
                errors.push(format!("plugin placement restore failed: {e}"));
                "failed"
            } else {
                "restored"
            }
        } else if self.placement_failed_to_arm {
            "placement refused; inspect CLI diagnostic"
        } else {
            "not needed"
        };
        if Instant::now() >= until {
            errors.push("E2E cleanup deadline expired".into());
        }
        let summary = format!(
            "e2e: launch={launch}; smoke={}; quit={quit_label}; appstates={appstates}; placement={restoration}",
            self.smoke
        );
        eprintln!("{summary}");

        let code = completion_code(
            failed || !errors.is_empty() || (self.launch_attempted && self.smoke != "passed"),
            quit,
        );
        if code != ExitCode::SUCCESS {
            if self.launch_attempted || self.placement_failed_to_arm || !errors.is_empty() {
                eprintln!("e2e: inspect the run and confirm AE, launcher children, and bundle placement are clear before retrying");
            }
            if let Err(e) = std::fs::write(
                self.run_dir.join("outcome.txt"),
                format!("{summary}\n{}\n", errors.join("\n")),
            ) {
                errors.push(format!("cannot record E2E outcomes: {e}"));
            }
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

        if Instant::now() >= until && !errors.iter().any(|e| e == "E2E cleanup deadline expired") {
            errors.push("E2E cleanup deadline expired".into());
        }
        for e in &errors {
            eprintln!("error: cleanup failed: {e}");
        }
        if Instant::now() >= until || !errors.is_empty() {
            ExitCode::FAILURE
        } else {
            code
        }
    }
}

fn tmp_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into()))
}

/// `<parent>/<prefix>-<cli pid>-<nanos>` — unique per invocation so
/// channels and preserved diagnostics never collide across runs.
fn unique_tmp_dir(parent: &Path, prefix: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    parent.join(format!("{prefix}-{}-{nanos}", std::process::id()))
}

/// Moves a failed run's directory to a preserved, triageable location
/// so trigger/result/ready markers and the AE stderr log survive.
/// Falls back to a recursive copy when rename cannot work.
fn preserve_run_dir(run_dir: &Path) -> Result<PathBuf, String> {
    let dest = unique_tmp_dir(
        run_dir.parent().ok_or("missing run directory parent")?,
        "aepic-e2e-failed",
    );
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
fn require_idle_ae(until: Instant) -> Result<(), String> {
    match ae_pids(until).map(|pids| !pids.is_empty()) {
        Ok(true) => Err(
            "After Effects is already running; quit it before `aepic test --e2e` \
             so the run cannot touch an in-use session"
                .to_string(),
        ),
        Ok(false) if Instant::now() < until => Ok(()),
        Ok(false) => Err("AE idle check completed after the work deadline".into()),
        Err(e) => Err(format!(
            "cannot check whether After Effects is running: {e}"
        )),
    }
}

/// Fresh per-invocation protocol directory:
/// `$TMPDIR/aepic-e2e-run-<cli pid>-<nanos>/`. Independent runs do not
/// share trigger, result, or ready files.
fn fresh_run_dir() -> PathBuf {
    unique_tmp_dir(&tmp_dir(), "aepic-e2e-run")
}

fn create_run_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    std::fs::create_dir(path)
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

#[cfg(test)]
mod tests {
    #[cfg(target_os = "macos")]
    #[test]
    fn own_audit_token_matches_process_generation() {
        let captured = super::Generation::capture(std::process::id())
            .unwrap()
            .words();
        let current = super::host_binding::current_token().unwrap();
        assert!(
            captured == current,
            "current host generation differs from PID capture"
        );
    }

    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn node_deadline_matches_node_hrtime() {
        let until = Instant::now() + Duration::from_secs(5);
        let output = child::output(
            Command::new("node")
                .arg("-e")
                .arg("const d=BigInt(process.env.AE_E2E_DEADLINE_NS); const n=process.hrtime.bigint(); \
                      if (!(d>n && d-n<=5000000000n)) process.exit(1);")
                .env("AE_E2E_DEADLINE_NS", node_deadline(until).unwrap().to_string()),
            until,
        ).unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(node_deadline(Instant::now()).is_err());
    }

    #[test]
    fn ae_launch_scopes_trigger_and_removes_legacy_binding() {
        let command =
            ae_launch_command("a/b", "0123456789abcdef", Path::new("/run dir/a_b.trigger"));
        assert!(command.get_args().eq([
            "-g",
            "--env",
            "AE_E2E_TRIGGER_V3_0123456789abcdef_612f62=/run dir/a_b.trigger",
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

    // --- termination-time ownership re-verification --------------------

    fn candidate_without_generation(started: &str) -> AeCandidate {
        AeCandidate {
            pid: 601,
            generation: None,
            app: PathBuf::from("/Applications/AE.app"),
            expected_exe: PathBuf::from("/Applications/AE.app/Contents/MacOS/After Effects"),
            started: started.to_string(),
            launch_epoch: Some(1_700_000_000.0),
            log: PathBuf::from("/nonexistent/run/ae-stderr.log"),
            ownership_lost: Cell::new(false),
        }
    }

    #[test]
    fn quit_requires_captured_generation() {
        assert_eq!(
            quit_ae(
                &candidate_without_generation("generation"),
                Instant::now() + PROBE_TIMEOUT
            ),
            QuitOutcome::Unconfirmed
        );
    }

    #[test]
    fn ownership_loss_is_latched_and_uncertain_exit_cannot_escalate() {
        let candidate = candidate_without_generation("generation");
        assert!(!candidate.still_owned(Instant::now()));
        assert!(candidate.ownership_lost.get());
        let mut signals = Vec::new();
        let mut checks = 0;
        let census_clear = true;
        let quit = quit_with(
            || {
                checks += 1;
                checks == 1
            },
            || census_clear,
            || census_clear,
            |sig| {
                signals.push(sig.to_owned());
                true
            },
            |_| None,
        );
        assert_eq!(quit, QuitOutcome::Unconfirmed);
        assert_eq!(checks, 1);
        assert!(signals.is_empty());
    }

    #[test]
    fn term_is_a_distinct_non_success_outcome() {
        assert_eq!(completion_code(false, None), ExitCode::SUCCESS);
        // Only the crash-artifact-backed CleanExit proves a normal
        // termination strongly enough for `0`.
        assert_eq!(
            completion_code(false, Some(QuitOutcome::CleanExit)),
            ExitCode::SUCCESS
        );
        assert_eq!(
            completion_code(true, Some(QuitOutcome::CleanExit)),
            ExitCode::FAILURE
        );
        // Disappearance after a quit request or TERM is "gone, exit
        // reason unproven" — never a normal-termination proof, so it
        // takes the same non-success tier and can never yield `0`.
        for outcome in [
            QuitOutcome::GoneAfterQuitRequest,
            QuitOutcome::GoneAfterTerm,
        ] {
            assert_eq!(completion_code(false, Some(outcome)), ExitCode::from(2));
            assert_eq!(completion_code(true, Some(outcome)), ExitCode::FAILURE);
        }
        assert_eq!(
            completion_code(true, Some(QuitOutcome::GoneAfterTerm)),
            ExitCode::FAILURE
        );
        assert_eq!(
            completion_code(false, Some(QuitOutcome::GoneAfterKill)),
            ExitCode::FAILURE
        );
        assert_eq!(
            completion_code(false, Some(QuitOutcome::Unconfirmed)),
            ExitCode::FAILURE
        );
    }

    /// #150 audit: quit-accept plus disappearance — including a crash
    /// or signal death after the request was accepted — is
    /// indistinguishable from a normal exit unless the crash-artifact
    /// watch stays quiet. Every outcome short of `CleanExit` is
    /// unproven and may never produce `0`.
    #[test]
    fn only_clean_exit_is_a_normal_exit_proof() {
        for outcome in [
            QuitOutcome::GoneAfterQuitRequest,
            QuitOutcome::GoneAfterTerm,
            QuitOutcome::GoneAfterKill,
            QuitOutcome::Unconfirmed,
        ] {
            assert_ne!(completion_code(false, Some(outcome)), ExitCode::SUCCESS);
        }
        assert_eq!(
            completion_code(false, Some(QuitOutcome::CleanExit)),
            ExitCode::SUCCESS
        );
    }

    /// The quit delivery script is bound to the verified generation:
    /// it resolves the recorded pid and requires the running app's
    /// bundle, executable, and launch date to equal the recorded
    /// values before `terminate()` — a reused pid on another install
    /// *or an instant relaunch of the same `.app`* is refused inside
    /// the script, not resolved by name.
    #[test]
    fn quit_request_script_binds_pid_bundle_executable_and_launch() {
        let script = quit_request_script(
            4321,
            Path::new("/Applications/AE Test.app"),
            Path::new("/Applications/AE Test.app/Contents/MacOS/After Effects"),
            1_700_000_000.5,
        );
        assert!(script.contains("runningApplicationWithProcessIdentifier(4321)"));
        assert!(script.contains("b.path.js == '/Applications/AE Test.app'"));
        assert!(script
            .contains("e.path.js == '/Applications/AE Test.app/Contents/MacOS/After Effects'"));
        assert!(script.contains("d = r.launchDate"));
        assert!(script.contains("Math.abs(d.timeIntervalSince1970 - 1700000000.5) < 0.001"));
        assert!(script.contains("r.terminate()"));
        // Paths are JS-escaped, not shell- or AppleScript-quoted.
        let quoted = quit_request_script(
            7,
            Path::new("/Apps/it's \\ here.app"),
            Path::new("/Apps/it's \\ here.app/Contents/MacOS/After Effects"),
            1.0,
        );
        assert!(quoted.contains("'/Apps/it\\'s \\\\ here.app'"));
    }

    /// A candidate whose launch date could not be captured cannot
    /// receive the quit request — the in-script generation binding
    /// would have nothing to compare against, so delivery fails
    /// closed to the signal path (which still requires the audit
    /// token generation).
    #[test]
    fn quit_request_requires_launch_epoch() {
        let mut ae = candidate_without_generation("generation");
        ae.launch_epoch = None;
        assert!(!request_graceful_quit(&ae, Instant::now() + PROBE_TIMEOUT));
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
        let census_clear = true;
        let outcome = quit_with(
            || ae.reverify(true, &[], Some("generation")),
            || census_clear,
            || panic!("must not request a graceful quit without ownership"),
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
                     single: bool,
                     graceful_ok: bool,
                     exits: &[bool],
                     expected_signals: &[&str],
                     expected_result: QuitOutcome| {
            let mut ownership = ownership.iter().copied();
            let mut exits = exits.iter().copied();
            let mut sent = Vec::new();
            let mut graceful_sent = 0;
            let result = quit_with(
                || ownership.next().expect("unexpected ownership check"),
                || single,
                || {
                    graceful_sent += 1;
                    graceful_ok
                },
                |sig| {
                    sent.push(sig.to_owned());
                    true
                },
                |_| Some(exits.next().expect("unexpected exit wait")),
            );
            assert_eq!(result, expected_result);
            assert_eq!(sent, expected_signals);
            assert!(ownership.next().is_none(), "missing ownership check");
            assert!(exits.next().is_none(), "missing exit wait");
            (graceful_sent, result)
        };

        // Ownership lost before anything: no quit request, no signal.
        check(
            &[false, false],
            true,
            true,
            &[],
            &[],
            QuitOutcome::Unconfirmed,
        );
        // Graceful request accepted and the process exits in grace —
        // but quit-accept plus disappearance is not normal-termination
        // proof (a crash after accept looks identical), so this is the
        // non-success tier, never `0`.
        let (n, r) = check(
            &[true],
            true,
            true,
            &[true],
            &[],
            QuitOutcome::GoneAfterQuitRequest,
        );
        assert_eq!(n, 1);
        assert_eq!(completion_code(false, Some(r)), ExitCode::from(2));
        // A sibling AE instance defeats the census: the Apple Event is
        // never addressed and termination falls back to signals.
        let (n, _) = check(
            &[true, true],
            false,
            true,
            &[true],
            &["TERM"],
            QuitOutcome::GoneAfterTerm,
        );
        assert_eq!(n, 0);
        // Quit delivery refused — including the in-script generation
        // binding rejecting a swapped pid/bundle after the census —
        // falls back to signals with zero quit requests delivered.
        check(
            &[true, true],
            true,
            false,
            &[true],
            &["TERM"],
            QuitOutcome::GoneAfterTerm,
        );
        // Graceful grace expires: escalate once, never resend the quit.
        let (n, _) = check(
            &[true, true],
            true,
            true,
            &[false, true],
            &["TERM"],
            QuitOutcome::GoneAfterTerm,
        );
        assert_eq!(n, 1);
        check(
            &[true, true, true],
            true,
            true,
            &[false, false, true],
            &["TERM", "KILL"],
            QuitOutcome::GoneAfterKill,
        );
        // Ownership lost during the graceful wait: zero further sends.
        let (n, _) = check(
            &[true, false],
            true,
            true,
            &[false],
            &[],
            QuitOutcome::Unconfirmed,
        );
        assert_eq!(n, 1);
        // Graceful grace expires and both escalations time out.
        check(
            &[true, true, true],
            true,
            true,
            &[false, false, false],
            &["TERM", "KILL"],
            QuitOutcome::Unconfirmed,
        );
        // A failed send is not retried, and signals still need proof.
        let (n, _) = check(
            &[true, false],
            true,
            false,
            &[],
            &[],
            QuitOutcome::Unconfirmed,
        );
        assert_eq!(n, 1);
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

    // --- diagnostics preservation -------------------------------------

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn session_finish_restores_bundle_and_handles_diagnostics() {
        use std::fs;

        let artifacts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp");
        fs::create_dir_all(&artifacts).unwrap();
        let temp = unique_tmp_dir(&artifacts, "placement-fixture");
        fs::create_dir(&temp).unwrap();

        for (case, published, failed) in [
            ("pre-publication", false, true),
            ("post-publication", true, true),
            ("success", true, false),
        ] {
            let root = temp.join(case);
            fs::create_dir(&root).unwrap();
            let plugins = root.join("plugins");
            let dest = plugins.join("Demo.bundle");
            let binary = Path::new("Contents/MacOS/demo");
            fs::create_dir_all(dest.join("Contents/MacOS")).unwrap();
            fs::write(dest.join(binary), b"old").unwrap();
            let mut install = InstallGuard::arm_at("Demo", &plugins, || Ok(())).unwrap();
            assert!(!dest.exists());
            if published {
                let source = root.join("new.bundle");
                fs::create_dir_all(source.join("Contents/MacOS")).unwrap();
                fs::write(source.join(binary), b"new").unwrap();
                assert_eq!(install.install(&source, "demo").unwrap(), b"new");
                assert_eq!(fs::read(dest.join(binary)).unwrap(), b"new");
            }
            let run_dir = root.join("run");
            fs::create_dir(&run_dir).unwrap();
            fs::write(run_dir.join("result.txt"), case).unwrap();
            let session = E2eSession {
                run_dir: run_dir.clone(),
                ae: None,
                install: Some(install),
                until: Instant::now() + PROBE_TIMEOUT,
                launch_attempted: false,
                placement_failed_to_arm: false,
                smoke: "not started",
                grant: None,
            };
            let expected = if failed {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            };
            assert_eq!(session.finish(failed), expected);
            assert_eq!(fs::read(dest.join(binary)).unwrap(), b"old");
            assert_eq!(plugins.read_dir().unwrap().count(), 1);
            assert!(!run_dir.exists());
            let preserved = root
                .read_dir()
                .unwrap()
                .map(|entry| entry.unwrap())
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with("aepic-e2e-failed-")
                })
                .filter(|entry| {
                    fs::read(entry.path().join("result.txt")).ok().as_deref()
                        == Some(case.as_bytes())
                })
                .count();
            assert_eq!(preserved, usize::from(failed), "{case}");
        }
        fs::remove_dir_all(&temp).unwrap();
    }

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

    #[cfg(any(
        target_os = "macos",
        all(target_os = "linux", target_pointer_width = "64")
    ))]
    #[test]
    fn launch_timeout_revokes_grant_restores_bundle_and_releases_lock() {
        use std::fs;
        let artifacts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp");
        fs::create_dir_all(&artifacts).unwrap();
        let root = unique_tmp_dir(&artifacts, "deadline-fixture");
        fs::create_dir(&root).unwrap();
        let lock = session_lock::acquire_at(&root, &root).unwrap();
        let plugins = root.join("plugins");
        let binary = Path::new("Contents/MacOS/demo");
        let original = plugins.join("Demo.bundle");
        let replacement = root.join("new.bundle");
        for (path, bytes) in [(&original, b"old"), (&replacement, b"new")] {
            fs::create_dir_all(path.join(binary.parent().unwrap())).unwrap();
            fs::write(path.join(binary), bytes).unwrap();
        }
        let mut install = InstallGuard::arm_at("Demo", &plugins, || Ok(())).unwrap();
        install.install(&replacement, "demo").unwrap();
        let run_dir = root.join("run");
        fs::create_dir(&run_dir).unwrap();
        let trigger = run_dir.join("demo.trigger");
        let token = [42; 8];
        let grant =
            host_binding::grant_until(&trigger, "test", token, Instant::now() + PROBE_TIMEOUT)
                .unwrap();
        assert!(host_binding::permits(&trigger, "test", token));
        let until = Instant::now() + Duration::from_millis(80);
        let err = child::status(Command::new("/bin/sleep").arg("0.4"), until).unwrap_err();
        assert!(err.to_string().contains("direct child reaped"), "{err}");
        record_work_error(&run_dir, &err.to_string());
        let session = E2eSession {
            run_dir,
            ae: None,
            install: Some(install),
            until,
            launch_attempted: true,
            placement_failed_to_arm: false,
            smoke: "not started",
            grant: Some(grant),
        };
        assert_eq!(session.finish(true), ExitCode::FAILURE);
        assert!(!host_binding::permits(&trigger, "test", token));
        assert_eq!(fs::read(original.join(binary)).unwrap(), b"old");
        assert_eq!(plugins.read_dir().unwrap().count(), 1);
        let saved = root
            .read_dir()
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.join("outcome.txt").is_file())
            .unwrap();
        assert!(fs::read_to_string(saved.join("outcome.txt"))
            .unwrap()
            .contains("quit=unconfirmed"));
        assert!(fs::read_to_string(saved.join("cli-error.txt"))
            .unwrap()
            .contains("direct child reaped"));
        assert!(saved.read_dir().unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".owner")));
        drop(lock);
        drop(session_lock::acquire_at(&root, &root).unwrap());
        fs::remove_dir_all(root).unwrap();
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
