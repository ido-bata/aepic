//! Post-quit crash evidence for the e2e clean-exit claim.
//!
//! A polite `terminate()` Apple Event followed by observed disappearance
//! does not prove AE exited normally — it could have crashed during
//! teardown. AE's crash path leaves two durable artifacts: a
//! `DiagnosticReports` `.ips` for the process and an
//! `After Effects Crash_*.aep` recovery project in `~/Documents`. Their
//! absence across a bounded watch window after disappearance is the
//! only positive evidence available without AE-internal hooks; any new
//! artifact, or an unreadable snapshot, keeps the outcome unproven.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

/// How long after disappearance the run watches for late crash
/// artifacts before accepting a clean-exit claim. Crash reports and
/// recovery projects are written during crash handling, seconds after
/// the process dies; the window only has to outlast that write.
pub const CLEAN_EXIT_WATCH: Duration = Duration::from_secs(10);

const POLL: Duration = Duration::from_millis(250);

/// The artifact names present at one point in time. Names are compared
/// across snapshots, so a report written for this run's crash — or a
/// recovery project AE saved on the way down — shows up as a new entry.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CrashSnapshot {
    diagnostic_reports: BTreeSet<String>,
    recovery_projects: BTreeSet<String>,
}

impl CrashSnapshot {
    /// True when `later` contains an artifact `earlier` did not — the
    /// signature of a crash inside the watched window.
    pub fn gained(&self, earlier: &CrashSnapshot) -> bool {
        self.diagnostic_reports
            .difference(&earlier.diagnostic_reports)
            .next()
            .is_some()
            || self
                .recovery_projects
                .difference(&earlier.recovery_projects)
                .next()
                .is_some()
    }
}

/// Snapshots both artifact locations under `home`. `None` when either
/// directory cannot be listed — an unreadable snapshot can never prove
/// cleanliness, so the caller must treat it as unproven.
pub fn snapshot(home: &Path) -> Option<CrashSnapshot> {
    snapshot_dirs(
        &home.join("Library/Logs/DiagnosticReports"),
        &home.join("Documents"),
    )
}

fn snapshot_dirs(reports_dir: &Path, docs_dir: &Path) -> Option<CrashSnapshot> {
    Some(CrashSnapshot {
        diagnostic_reports: artifact_names(reports_dir, "After Effects", None)?,
        recovery_projects: artifact_names(docs_dir, "After Effects Crash", Some(".aep"))?,
    })
}

/// File names in `dir` starting with `prefix` (and ending with `suffix`
/// when given). Read errors propagate as `None` — partial snapshots
/// would silently hide a new artifact.
fn artifact_names(dir: &Path, prefix: &str, suffix: Option<&str>) -> Option<BTreeSet<String>> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut names = BTreeSet::new();
    for entry in entries {
        let entry = entry.ok()?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(prefix) {
            continue;
        }
        if let Some(suffix) = suffix {
            if !name.ends_with(suffix) {
                continue;
            }
        }
        names.insert(name);
    }
    Some(names)
}

/// Watches for crash artifacts until `deadline`, then reports whether
/// the final snapshot shows none beyond `baseline`. The full window is
/// always observed — artifacts can be written late in crash handling,
/// so an early quiet period proves nothing. An expired deadline or an
/// unreadable snapshot answers `false` (unproven, never clean).
pub fn observe_clean(home: &Path, baseline: &CrashSnapshot, until: Instant) -> bool {
    observe_clean_for(home, baseline, CLEAN_EXIT_WATCH, until)
}

/// `observe_clean` with an explicit watch window so tests do not wait
/// the production duration.
pub fn observe_clean_for(
    home: &Path,
    baseline: &CrashSnapshot,
    watch: Duration,
    until: Instant,
) -> bool {
    let deadline = (Instant::now() + watch).min(until);
    while Instant::now() < deadline {
        std::thread::sleep(POLL.min(deadline.saturating_duration_since(Instant::now())));
    }
    match snapshot(home) {
        Some(current) => !current.gained(baseline),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aepic-crash-evidence-{}-{}",
            std::process::id(),
            tag
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Library/Logs/DiagnosticReports")).unwrap();
        fs::create_dir_all(dir.join("Documents")).unwrap();
        dir
    }

    #[test]
    fn snapshot_collects_only_matching_artifacts() {
        let home = scratch("snapshot");
        let reports = home.join("Library/Logs/DiagnosticReports");
        let docs = home.join("Documents");
        fs::create_dir_all(&reports).unwrap();
        fs::create_dir_all(&docs).unwrap();
        fs::write(reports.join("After Effects-2026-01-01-000000.ips"), b"{}").unwrap();
        fs::write(reports.join("After Effects Helper-2026.ips"), b"{}").unwrap();
        fs::write(reports.join("OtherApp-2026.ips"), b"{}").unwrap();
        fs::write(docs.join("After Effects Crash_7.aep"), b"").unwrap();
        fs::write(docs.join("After Effects Crash Data"), b"").unwrap();
        fs::write(docs.join("notes.txt"), b"").unwrap();

        let snap = snapshot_dirs(&reports, &docs).unwrap();
        assert_eq!(snap.diagnostic_reports.len(), 2);
        assert!(snap
            .diagnostic_reports
            .contains("After Effects-2026-01-01-000000.ips"));
        assert!(snap
            .diagnostic_reports
            .contains("After Effects Helper-2026.ips"));
        assert_eq!(snap.recovery_projects.len(), 1);
        assert!(snap.recovery_projects.contains("After Effects Crash_7.aep"));
    }

    #[test]
    fn gained_detects_new_artifacts_in_either_location() {
        let mut before = CrashSnapshot::default();
        before.diagnostic_reports.insert("old.ips".into());
        let mut after = before.clone();
        assert!(!after.gained(&before));
        after
            .recovery_projects
            .insert("After Effects Crash_8.aep".into());
        assert!(after.gained(&before));
    }

    #[test]
    fn snapshot_fails_closed_on_unreadable_dir() {
        let missing = Path::new("/nonexistent-aepic-path");
        assert!(snapshot_dirs(missing, missing).is_none());
    }

    #[test]
    fn observe_clean_reports_quiet_window() {
        let home = scratch("observe");
        let baseline = snapshot(&home).unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        assert!(observe_clean_for(
            &home,
            &baseline,
            Duration::from_millis(50),
            until
        ));
    }

    #[test]
    fn observe_clean_fails_on_late_artifact() {
        let home = scratch("observe-late");
        let reports = home.join("Library/Logs/DiagnosticReports");
        let docs = home.join("Documents");
        fs::create_dir_all(&reports).unwrap();
        fs::create_dir_all(&docs).unwrap();
        let baseline = snapshot(&home).unwrap();
        fs::write(reports.join("After Effects-2026-02-02-000000.ips"), b"{}").unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        assert!(!observe_clean_for(
            &home,
            &baseline,
            Duration::from_millis(50),
            until
        ));
    }
}
