//! Startup-modal watch for `aepic test --e2e`.
//!
//! AE can block its main thread on a `CFUserNotificationDisplayAlert`
//! when macOS delivers a pending UserNotificationCenter alert — in
//! practice AE's own crash notifications left behind by earlier forced
//! terminations of previous runs. While blocked, the plugin never
//! becomes ready or the AEGP idle hook stops draining commands, the
//! run times out into another forced kill, and that kill posts yet
//! another alert. The watcher closes the loop from inside the run:
//! it watches the run's `--stderr` log for the alert line, then asks
//! UserNotificationCenter (best effort, macOS only) to dismiss only
//! windows whose text mentions After Effects. One sweep also runs
//! before launch. Every attempt is recorded in the run directory;
//! query or click failures are reported, never fatal.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::Command;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
use super::child;
#[cfg(target_os = "macos")]
use super::{phase_until, PROBE_TIMEOUT};

/// stderr marker AE prints when its main thread enters
/// `CFUserNotificationDisplayAlert` — the block starts at this line.
const ALERT_MARKER: &str = "CFUserNotificationDisplayAlert";

/// How often the watcher re-reads the stderr tail.
const POLL: Duration = Duration::from_millis(700);

/// Minimum spacing between dismissal attempts.
const DISMISS_INTERVAL: Duration = Duration::from_secs(3);

/// Cap on retained stderr tail scanned for the marker; the marker is
/// a single log line far shorter than this.
const TAIL_BYTES: u64 = 64 * 1024;

/// Best-effort pre-launch sweep plus a bounded background watcher.
/// Returns immediately; the watcher exits at `until` or process exit.
pub(super) fn start(log: PathBuf, run_dir: PathBuf, until: Instant) {
    sweep(&run_dir, until, "pre-launch");
    std::thread::spawn(move || watch(log, run_dir, until));
}

fn watch(log: PathBuf, run_dir: PathBuf, until: Instant) {
    let mut offset = 0u64;
    let mut alerted = false;
    let mut last_dismiss = Instant::now() - DISMISS_INTERVAL;
    while Instant::now() < until {
        if !alerted && stderr_tail_has_alert(&log, &mut offset) {
            alerted = true;
            note(&run_dir, "AE stderr reports CFUserNotificationDisplayAlert — main thread blocked on a notification");
        }
        if alerted && last_dismiss.elapsed() >= DISMISS_INTERVAL {
            last_dismiss = Instant::now();
            sweep(&run_dir, until, "alert");
        }
        std::thread::sleep(POLL);
    }
}

/// Reads bytes appended to `log` since `offset`, updates `offset`,
/// and reports whether [`ALERT_MARKER`] appears in them. A marker
/// split across two reads is caught by rescanning the retained tail.
fn stderr_tail_has_alert(log: &Path, offset: &mut u64) -> bool {
    let Ok(mut file) = std::fs::File::open(log) else {
        return false;
    };
    let Ok(len) = file.metadata().map(|m| m.len()) else {
        return false;
    };
    if len < *offset {
        // Log was recreated; restart from the beginning.
        *offset = 0;
    }
    let start = len.saturating_sub(TAIL_BYTES).max(*offset);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return false;
    }
    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() {
        return false;
    }
    *offset = len;
    let text = String::from_utf8_lossy(&buf);
    text.contains(ALERT_MARKER)
}

/// One dismissal sweep. Returns the number of windows dismissed, or
/// records why the sweep could not run.
fn sweep(run_dir: &Path, until: Instant, phase: &str) {
    match dismiss_ae_alerts(until) {
        Ok(0) => {}
        Ok(n) => {
            note(
                run_dir,
                &format!("{phase}: dismissed {n} After Effects notification alert(s)"),
            );
            eprintln!("e2e: {phase} — dismissed {n} AE notification alert(s)");
        }
        Err(e) => note(run_dir, &format!("{phase}: notification sweep failed: {e}")),
    }
}

fn note(run_dir: &Path, message: &str) {
    let path = run_dir.join("modal-watch.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "{secs} {message}");
    }
}

/// JXA: click "OK" on every UserNotificationCenter window whose text
/// mentions After Effects; print the dismissed count. Other apps'
/// notifications are never touched.
#[cfg(target_os = "macos")]
fn dismiss_ae_alerts(until: Instant) -> Result<usize, String> {
    let script = r#"
var se = Application("System Events");
var procs = se.processes.whose({name: "UserNotificationCenter"});
if (procs.length === 0) { "0"; }
else {
  var proc = procs[0];
  var n = 0;
  var wins = proc.windows();
  for (var i = wins.length - 1; i >= 0; i--) {
    var w = wins[i];
    var text = "";
    try {
      text = w.staticTexts().map(function(t){ return t.value() || ""; }).join(" ");
    } catch (e) {}
    if (text.indexOf("After Effects") === -1) { continue; }
    var btns = w.buttons();
    for (var j = 0; j < btns.length; j++) {
      try {
        if (btns[j].name() === "OK") { btns[j].click(); n++; break; }
      } catch (e) {}
    }
  }
  n.toString();
}
"#;
    let out = child::output(
        Command::new("osascript").args(["-l", "JavaScript", "-e", script]),
        phase_until(until, PROBE_TIMEOUT),
    )
    .map_err(|e| format!("osascript spawn: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "osascript exit {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let count: usize = std::str::from_utf8(&out.stdout)
        .map_err(|_| "osascript output not utf-8".to_string())?
        .trim()
        .parse()
        .map_err(|_| format!("unexpected osascript output: {:?}", out.stdout))?;
    Ok(count)
}

#[cfg(not(target_os = "macos"))]
fn dismiss_ae_alerts(_: Instant) -> Result<usize, String> {
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn marker_detected_in_appended_bytes() {
        let dir = std::env::temp_dir().join(format!("aepic-modal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("ae-stderr.log");
        std::fs::write(&log, "plugin registered\n").unwrap();
        let mut offset = 0;
        assert!(!stderr_tail_has_alert(&log, &mut offset));
        let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
        writeln!(
            f,
            "2027 CFUserNotificationDisplayAlert: called from main thread"
        )
        .unwrap();
        drop(f);
        assert!(stderr_tail_has_alert(&log, &mut offset));
        assert!(!stderr_tail_has_alert(&log, &mut offset));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_log_is_not_an_alert() {
        let mut offset = 0;
        assert!(!stderr_tail_has_alert(
            Path::new("/nonexistent/ae-stderr.log"),
            &mut offset
        ));
    }
}
