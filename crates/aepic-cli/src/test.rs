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
//!   only to the AE launch this command owns, via `AE_E2E_TRIGGER` in
//!   the `open --env` environment — a foreign or user-launched
//!   instance never sees the path and its e2e build stays inert (no
//!   ready marker, no drain, no result writes);
//! - ownership is proven before any command is delivered: the ready
//!   marker must name this project's `plugin.identifier`, the installed
//!   build hash, *and* the pid of an AE process this run launched —
//!   proven either by the `--stderr` fd only this launch inherits or
//!   by the env-bound marker itself; an unprovable target refuses
//!   delivery;
//! - cleanup signals the launched instance only while ownership
//!   re-verifies (same generation, same proof — never a bare pid or
//!   `kill -0`); failure to verify termination fails the run. App Nap
//!   is only disabled for an instance we launch and restored afterwards. A
//!   pre-existing same-named bundle in the shared plugins dir is
//!   protected and restored, and cleanup failures fail the run;
//! - the plugin-side `session_begin` invoker refuses to run against a
//!   project that already has content, so user work is never modified.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use aepic_build::bundle;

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

    // 3. Run-scoped protocol channel. The directory is unique per
    //    invocation and its path reaches the plugin only through
    //    `AE_E2E_TRIGGER` in the environment of the AE launch below —
    //    no other process can see or consume it, and an AE instance
    //    without the variable keeps its e2e build fully inert. The
    //    `--stderr` log inside the run dir doubles as the ownership
    //    proof: only the process this launch spawned inherits that fd.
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
        ae: Vec::new(),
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
    let env_arg = format!("AE_E2E_TRIGGER={}", trigger.display());
    let ok = Command::new("open")
        .arg("-g")
        .arg("--env")
        .arg(&env_arg)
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

    // Look for a sole AE main process with this run's log as writable
    // stderr; a pgrep observation alone does not establish ownership.
    // A timeout leaves the ready marker as the remaining proof.
    let fd_pid = match wait_fd_owned(log_path, AE_PID_TIMEOUT) {
        Ok(pid) => pid,
        Err(e) => {
            eprintln!("error: {e}");
            return true;
        }
    };
    if let Some(pid) = fd_pid {
        session
            .ae
            .push(OwnedAe::new(pid, OwnershipProof::StderrFd, log_path));
        eprintln!(
            "e2e: AE pid {pid} proven via stderr fd ({:.1}s after launch)",
            launched.elapsed().as_secs_f64()
        );
    }

    // Wait for the e2e plugin to signal readiness *with its identity
    // and host pid*. A marker from another plugin, an older session,
    // or a process this run did not launch is rejected instead of
    // producing a false PASS. The marker's pid is itself an ownership
    // proof — only the env-carrying instance can see the trigger path
    // and write it — so when the fd proof was unavailable the marker
    // still establishes which process may be terminated later.
    let marker_pid = match wait_ready(
        ready,
        &cfg.id,
        Some(expected_build.as_str()),
        fd_pid,
        ready_timeout(),
    ) {
        Ok(pid) => pid,
        Err(e) => {
            eprintln!("error: {e}");
            // Look for a late fd proof only if no process was adopted.
            // A different holder cannot replace an already adopted process.
            if session.ae.is_empty() {
                match wait_fd_owned(log_path, Duration::from_secs(15)) {
                    Ok(Some(pid)) => {
                        session
                            .ae
                            .push(OwnedAe::new(pid, OwnershipProof::StderrFd, log_path))
                    }
                    Ok(None) => eprintln!(
                        "warning: could not prove ownership of the launched AE; \
                         if it is still running, quit it manually"
                    ),
                    Err(e2) => eprintln!("warning: ownership re-check failed: {e2}"),
                }
            }
            return true;
        }
    };
    if fd_pid != Some(marker_pid) {
        // The marker proves env possession at write time; bound the
        // pid's generation by the marker's own mtime so a pid reused
        // after the write cannot be adopted as ours.
        let bound = std::fs::metadata(ready)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);
        match bound.and_then(|b| {
            OwnedAe::new(marker_pid, OwnershipProof::ReadyMarker, log_path).with_generation_bound(b)
        }) {
            Some(ae) => session.ae.push(ae),
            None => {
                eprintln!("error: ready-marker pid {marker_pid} failed the generation bound");
                return true;
            }
        }
    }
    eprintln!(
        "e2e: plugin ready ({:.1}s after launch)",
        launched.elapsed().as_secs_f64()
    );

    // The ready marker only proves the panel's timer fired. A no-op
    // ping through the trigger proves the AEGP idle-hook command path
    // actually drains commands before smoke starts mutating anything.
    if session.ae.len() != 1 || !session.ae[0].still_owned() {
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
    if session.ae.len() != 1 || !session.ae[0].still_owned() {
        eprintln!("error: could not verify AE ownership before smoke");
        return true;
    }
    !run_smoke(cfg, trigger)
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

/// How an AE process was proven to belong to this run.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OwnershipProof {
    /// The sole AE main process with this run's log open for writing
    /// on descriptor 2. Can be observed before ready.
    StderrFd,
    /// The ready marker named this pid. The marker is env-bound, so it
    /// can only be written by our launch; used when the fd proof was
    /// unavailable. Guarded against PID reuse by start time.
    ReadyMarker,
}

/// An AE process proven to be this run's instance. Observation
/// (pgrep/lsof candidates) is kept strictly separate from this
/// confirmation: nothing is terminated on a candidate alone.
struct OwnedAe {
    pid: u32,
    proof: OwnershipProof,
    /// `ps -o lstart` captured at confirmation; a reused pid reports a
    /// different start time and fails re-verification.
    started: String,
    log: PathBuf,
}

impl OwnedAe {
    fn new(pid: u32, proof: OwnershipProof, log: &Path) -> Self {
        Self {
            pid,
            proof,
            started: process_started(pid).unwrap_or_default(),
            log: log.to_path_buf(),
        }
    }

    /// Applies the generation bound for proofs adopted after the fact.
    /// `ReadyMarker` is written while the process is alive, so its
    /// pid must have started no later than the marker file's mtime
    /// (plus clock skew): a pid reused after the marker was written
    /// starts later and fails adoption. Residual window: `etime` and
    /// mtime are both second-granularity, so a pid reused within ~2s
    /// of the marker write can still pass — irreducible without a
    /// kernel-level generation token, and commands still cannot reach
    /// it because delivery is bound to the run's env, not the pid.
    /// `StderrFd` does not use the marker's time bound; it is
    /// rechecked against the live descriptor and the captured start time.
    /// Returns `None` when the bound cannot be proven.
    fn with_generation_bound(self, bound_epoch: i64) -> Option<Self> {
        const SKEW_SECS: i64 = 2;
        if self.proof != OwnershipProof::ReadyMarker {
            return Some(self);
        }
        match process_start_epoch(self.pid) {
            Some(start) if start <= bound_epoch + SKEW_SECS => Some(self),
            _ => None,
        }
    }

    /// Rechecks the AE main PID and proof before command delivery or
    /// signaling. Read the process start time last to detect a PID
    /// change during the preceding observations.
    fn still_owned(&self) -> bool {
        let Ok(mains) = ae_pids() else {
            return false;
        };
        let in_ae = mains.contains(&self.pid);
        if !in_ae {
            return false;
        }
        let holders = match self.proof {
            OwnershipProof::StderrFd => {
                fd_owned_candidates(&stderr_holders(&self.log).unwrap_or_default(), &mains)
            }
            OwnershipProof::ReadyMarker => Vec::new(),
        };
        let started_now = process_started(self.pid);
        self.reverify(in_ae, &holders, started_now.as_deref())
    }

    /// Pure re-verification decision, split out so the audit
    /// counterexamples (foreign AE, PID reuse, lost proof) are
    /// testable without live processes.
    fn reverify(&self, in_ae: bool, holders: &[u32], started_now: Option<&str>) -> bool {
        in_ae
            && !self.started.is_empty()
            && started_now == Some(self.started.as_str())
            && (self.proof == OwnershipProof::ReadyMarker || holders == [self.pid])
    }
}

/// Start time of `pid` (`ps -o lstart=`), used to detect PID reuse.
fn process_started(pid: u32) -> Option<String> {
    let out = Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// Approximate start time of `pid` as unix seconds, derived from
/// `ps -o etime=` (elapsed `[[dd-]hh:]mm:ss`). Used to bound the
/// ReadyMarker proof: the marker was written while the process was
/// alive, so a pid whose start postdates the marker's mtime is a
/// reused pid, not the launch that wrote it.
fn process_start_epoch(pid: u32) -> Option<i64> {
    let out = Command::new("ps")
        .args(["-o", "etime=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let elapsed = etime_seconds(String::from_utf8_lossy(&out.stdout).trim())?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    Some(now - elapsed as i64)
}

/// Parses `ps` etime `[[dd-]hh:]mm:ss` into seconds.
fn etime_seconds(s: &str) -> Option<u64> {
    let (days, rest) = match s.split_once('-') {
        Some((d, r)) => (d.parse::<u64>().ok()?, r),
        None => (0, s),
    };
    let parts: Vec<&str> = rest.split(':').collect();
    let hms = match parts.as_slice() {
        [m, s] => m.parse::<u64>().ok()? * 60 + s.parse::<u64>().ok()?,
        [h, m, s] => {
            h.parse::<u64>().ok()? * 3600 + m.parse::<u64>().ok()? * 60 + s.parse::<u64>().ok()?
        }
        _ => return None,
    };
    Some(days * 86_400 + hms)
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
            Ok(parse_stderr_holders(fields))
        }
        Some(1) if out.stdout.is_empty() && out.stderr.is_empty() => Ok(Vec::new()),
        _ => Err(format!(
            "lsof did not complete cleanly ({}): {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )),
    }
}

fn parse_stderr_holders(fields: &str) -> Vec<u32> {
    let mut pid = None;
    let mut stderr = false;
    let mut holders = Vec::new();
    for line in fields.lines() {
        if let Some(value) = line.strip_prefix('p') {
            pid = value.parse::<u32>().ok().filter(|&p| p > 0);
            stderr = false;
        } else if let Some(fd) = line.strip_prefix('f') {
            stderr = fd == "2";
        } else if stderr && matches!(line, "aw" | "au") {
            if let Some(p) = pid {
                holders.push(p);
            }
            stderr = false;
        }
    }
    holders
}

/// The ownership candidates: processes holding the run's stderr log
/// that are also AE main processes. A foreign AE that appeared first
/// never holds our fd, so it can never become a candidate — and a
/// bare pgrep observation is never treated as ownership.
fn fd_owned_candidates(holders: &[u32], ae_main: &[u32]) -> Vec<u32> {
    holders
        .iter()
        .copied()
        .filter(|p| ae_main.contains(p))
        .collect()
}

/// Waits for the AE main process holding this run's `--stderr` log.
/// Returns `Ok(None)` on timeout — the ready marker remains an
/// independent ownership proof for the same launch, so a missing fd
/// observation is not by itself fatal. Multiple candidates are
/// ambiguous and fail closed.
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

/// PIDs of running AE main processes across all installed versions.
/// `pgrep -f` matches the full command line; `( |$)` keeps helper
/// executables sharing `Contents/MacOS` (crashpad, dynamiclink — they
/// linger after the app quits) from faking a running instance, without
/// depending on the resolved bundle path or version. Exit 0 = match,
/// 1 = no match; every other outcome is an error so the caller aborts
/// instead of guessing.
fn ae_pids() -> Result<Vec<u32>, String> {
    let out = Command::new("pgrep")
        .args(["-f", r"/Contents/MacOS/After Effects( |$)"])
        .output()
        .map_err(|e| format!("pgrep failed to run: {e}"))?;
    match out.status.code() {
        Some(0) | Some(1) => {}
        other => return Err(format!("pgrep exited with code {other:?}")),
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().parse::<u32>().ok())
        .collect())
}

/// Whether an AE main process is running, fail-closed across versions.
fn ae_running() -> Result<bool, String> {
    ae_pids().map(|pids| !pids.is_empty())
}

fn pid_alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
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
    !pid_alive(pid) && ae_pids().is_ok_and(|pids| !pids.contains(&pid))
}

/// Sends a signal to a specific PID. AE versions share a bundle ID,
/// so a quit addressed by bundle ID could target another instance.
fn signal_ae(pid: u32, sig: &str) -> bool {
    Command::new("kill")
        .args([format!("-{sig}"), pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Requests termination with `SIGTERM`, which does not guarantee a
/// clean Adobe shutdown. Escalation to `SIGKILL` requires fresh proof.
fn quit_ae(ae: &OwnedAe) -> bool {
    quit_with(
        || ae.still_owned(),
        |sig| signal_ae(ae.pid, sig),
        |timeout| wait_pid_exit(ae.pid, timeout),
    )
}

fn quit_with(
    mut owned: impl FnMut() -> bool,
    mut signal: impl FnMut(&str) -> bool,
    mut exited: impl FnMut(Duration) -> bool,
) -> bool {
    for (sig, timeout) in [("TERM", QUIT_GRACE), ("KILL", QUIT_FORCE_WAIT)] {
        if !owned() || !signal(sig) {
            return false;
        }
        if exited(timeout) {
            return true;
        }
    }
    false
}

/// Everything a launched e2e AE instance touched, owned by one guard.
/// `finish` runs on every exit path — smoke success, smoke failure,
/// ready timeout, launch failure — and returns the run's exit code:
/// cleanup failures (AE that would not quit, plugin placement that
/// could not be restored, App Nap, run dir) turn even a smoke pass
/// into a failure rather than being warned away.
struct E2eSession {
    run_dir: PathBuf,
    ae: Vec<OwnedAe>,
    app_nap: Option<AppNapGuard>,
    install: Option<InstallGuard>,
}

impl E2eSession {
    /// Returns failure if the test run or any of its cleanup failed.
    fn finish(mut self, failed: bool) -> ExitCode {
        let mut errors: Vec<String> = Vec::new();

        for ae in std::mem::take(&mut self.ae) {
            if !quit_ae(&ae) {
                errors.push(format!(
                    "could not terminate After Effects (pid {}) with verified ownership and exit",
                    ae.pid
                ));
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
/// `$TMPDIR/aepic-e2e-run-<cli pid>-<nanos>/`. Unique per run so the
/// channel exists only for the AE launch that receives its path via
/// `AE_E2E_TRIGGER` — there is no shared file a foreign process could
/// find and consume first.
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

/// Waits for the ready marker, then verifies it names `expected_id`,
/// the installed build, *and* — when the fd proof already identified
/// the host — the pid of the AE process this run launched. A marker
/// from a different plugin, an older session, or a process we did not
/// start fails immediately — waiting longer cannot fix a wrong target,
/// and commands are never delivered to an unproven one. Returns the
/// marker's host pid: the marker is env-bound, so that pid is itself
/// proof of ownership for the launch.
fn wait_ready(
    path: &Path,
    expected_id: &str,
    expected_build: Option<&str>,
    expected_pid: Option<u32>,
    timeout: Duration,
) -> Result<u32, String> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if let Ok(content) = std::fs::read_to_string(path) {
            return match parse_ready(&content) {
                Some((id, _version, build, pid))
                    if id == expected_id
                        && expected_build.is_none_or(|want| build == want)
                        && expected_pid.is_none_or(|want| pid == want) =>
                {
                    Ok(pid)
                }
                Some((id, _version, _build, _pid)) if id != expected_id => Err(format!(
                    "e2e plugin identity mismatch: expected `{expected_id}`, \
                     ready marker reports `{id}` (wrong plugin or stale build?)"
                )),
                Some((_id, _version, build, _pid))
                    if expected_build.is_some_and(|want| build != want) =>
                {
                    Err(format!(
                        "e2e build mismatch: installed plugin build `{build}` does not \
                         match the ready marker — AE is likely running a stale \
                         build; restart AE and retry"
                    ))
                }
                Some((_id, _version, _build, pid))
                    if expected_pid.is_some_and(|want| pid != want) =>
                {
                    Err(format!(
                        "e2e ownership mismatch: this run launched AE pid {}, \
                         but the ready marker reports pid {pid} — refusing to \
                         deliver commands to an unproven target",
                        expected_pid.unwrap_or(0)
                    ))
                }
                Some((id, _version, build, pid)) => Err(format!(
                    "e2e ready marker does not match this run: \
                     expected id `{expected_id}`, build `{expected_build:?}`, \
                     pid {:?}; marker reports id `{id}`, build `{build}`, pid {pid}",
                    expected_pid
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
    pid_alive(pid)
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
    fn run_dir_is_unique_per_invocation() {
        let a = fresh_run_dir();
        let b = fresh_run_dir();
        assert_ne!(a, b);
        assert!(a
            .to_string_lossy()
            .contains(&format!("aepic-e2e-run-{}-", std::process::id())));
    }

    #[test]
    fn etime_parses_ps_formats() {
        assert_eq!(etime_seconds("00:05"), Some(5));
        assert_eq!(etime_seconds("01:23"), Some(83));
        assert_eq!(etime_seconds("1:02:03"), Some(3723));
        assert_eq!(
            etime_seconds("2-03:04:05"),
            Some(2 * 86_400 + 3 * 3600 + 4 * 60 + 5)
        );
        assert_eq!(etime_seconds(""), None);
        assert_eq!(etime_seconds("abc"), None);
        assert_eq!(etime_seconds("1:2:3:4"), None);
    }

    #[test]
    fn generation_bound_rejects_unproven_marker_pid() {
        // A ReadyMarker proof for a pid that no longer exists cannot be
        // generation-bound — fail closed.
        let ae = OwnedAe::new(
            999_999_999,
            OwnershipProof::ReadyMarker,
            Path::new("/dev/null"),
        );
        assert!(ae.with_generation_bound(0).is_none());
        // FD proof does not use the marker's time bound.
        let ae = OwnedAe::new(
            999_999_999,
            OwnershipProof::StderrFd,
            Path::new("/dev/null"),
        );
        assert!(ae.with_generation_bound(0).is_some());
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
        let err = wait_ready(
            &ready,
            "com.example.p",
            None,
            Some(111),
            Duration::from_secs(1),
        )
        .unwrap_err();
        assert!(err.contains("identity mismatch"), "{err}");
        assert!(err.contains("com.other.plugin"), "{err}");

        std::fs::write(&ready, "garbage line\n").unwrap();
        assert!(wait_ready(
            &ready,
            "com.example.p",
            None,
            Some(111),
            Duration::from_secs(1)
        )
        .is_err());

        std::fs::write(&ready, "ready com.example.p 0.1.0 h1 111\n").unwrap();
        assert!(wait_ready(
            &ready,
            "com.example.p",
            None,
            Some(111),
            Duration::from_secs(1)
        )
        .is_ok());

        // Same plugin id but a different build fingerprint must fail —
        // that is the stale-build case.
        let err = wait_ready(
            &ready,
            "com.example.p",
            Some("deadbeef"),
            Some(111),
            Duration::from_secs(1),
        )
        .unwrap_err();
        assert!(err.contains("build mismatch"), "{err}");
        assert!(wait_ready(
            &ready,
            "com.example.p",
            Some("h1"),
            Some(111),
            Duration::from_secs(1)
        )
        .is_ok());

        // A marker from a different host pid must fail — that is the
        // foreign-AE-instance case.
        let err = wait_ready(
            &ready,
            "com.example.p",
            Some("h1"),
            Some(222),
            Duration::from_secs(1),
        )
        .unwrap_err();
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

    fn owned(proof: OwnershipProof, started: &str) -> OwnedAe {
        OwnedAe {
            pid: 601,
            proof,
            started: started.to_string(),
            log: PathBuf::from("/nonexistent/run/ae-stderr.log"),
        }
    }

    #[test]
    fn reverify_never_terminates_unproven_or_reused() {
        let fd = owned(OwnershipProof::StderrFd, "generation");
        assert!(fd.reverify(true, &[601], Some("generation")));
        assert!(!fd.reverify(true, &[601], Some("new generation")));
        assert!(!fd.reverify(true, &[601], None));
        assert!(!fd.reverify(true, &[601], Some("")));
        assert!(!fd.reverify(true, &[601, 700], Some("generation")));
        assert!(!fd.reverify(true, &[700], Some("generation")));
        assert!(!fd.reverify(true, &[], Some("generation")));
        assert!(!fd.reverify(false, &[601], Some("generation")));
        let unstarted_fd = owned(OwnershipProof::StderrFd, "");
        assert!(!unstarted_fd.reverify(true, &[601], Some("")));

        // ReadyMarker proof: same generation passes, a reused pid with
        // a different start time fails, and a lost start time fails.
        let marker = owned(OwnershipProof::ReadyMarker, "Mon Jan  1 00:00:00 2024");
        assert!(marker.reverify(true, &[], Some("Mon Jan  1 00:00:00 2024")));
        assert!(!marker.reverify(true, &[], Some("Tue Jan  2 00:00:00 2024")));
        assert!(!marker.reverify(true, &[], None));
        assert!(!marker.reverify(false, &[], Some("Mon Jan  1 00:00:00 2024")));
        // A marker-owned process whose start time was never captured
        // can never re-verify.
        let unstarted = owned(OwnershipProof::ReadyMarker, "");
        assert!(!unstarted.reverify(true, &[], Some("anything")));
        assert!(!unstarted.reverify(true, &[], None));
    }

    #[test]
    fn quit_requires_proof_and_observed_exit() {
        let check = |ownership: &[bool],
                     send_ok: bool,
                     exits: &[bool],
                     expected_signals: &[&str],
                     expected_result: bool| {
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

        check(&[false], true, &[], &[], false);
        check(&[true, false], true, &[false], &["TERM"], false);
        check(&[true], true, &[true], &["TERM"], true);
        check(&[true, true], true, &[false, true], &["TERM", "KILL"], true);
        check(&[true], false, &[], &["TERM"], false);
        check(
            &[true, true],
            true,
            &[false, false],
            &["TERM", "KILL"],
            false,
        );
    }

    // --- fd-based ownership proof -------------------------------------

    #[test]
    fn parses_only_writable_stderr_holders() {
        let fields = "p601\nf2\naw\np602\nf3\naw\np603\nf2\nar\np604\nf2\nau\n";
        assert_eq!(parse_stderr_holders(fields), vec![601, 604]);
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
