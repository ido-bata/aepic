//! `AppStates` registry hygiene for `com.Adobe.After Effects`.
//!
//! Ported from ae-a8n `platform/darwin/state-registry.ts` (#466/#477):
//! After Effects records each session under `AppStates` in its defaults
//! domain, and an entry whose `ProcessID` is dead re-arms the BirthPrefs
//! crash-repair modal on the next launch — the self-reinforcing loop
//! that blocks e2e startup. Two hooks mirror upstream:
//!
//! - `sweep_stale` runs before launch and removes entries whose pid is
//!   not a live AE session (the e2e census proves none are running, so
//!   every recorded session is stale).
//! - `scrub_pid` runs after this run's AE is proven gone and removes
//!   only the entries that pid wrote.
//!
//! Both are best-effort by contract: a failure is reported to the
//! caller, never panics, and never blocks the run they serve.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::Value;

use super::child;
use super::{phase_until, tmp_dir, unique_tmp_dir, PROBE_TIMEOUT};

/// The defaults domain `appstatemanager` writes `AppStates` into.
pub const DOMAIN: &str = "com.Adobe.After Effects";

/// What one registry edit did.
#[derive(Debug, PartialEq, Eq)]
pub enum Edit {
    /// Entries were removed; the count is the number of `AppStates` keys.
    Edited(usize),
    /// No plist file, no `AppStates`, or nothing matched the selector.
    Absent,
}

/// `AppStates` keys whose entry records `pid` as its `ProcessID` —
/// the post-quit scrub selector. pid is the dead process's own
/// identity; only an After Effects writes these records.
pub fn session_ids(app_states: &Value, pid: u32) -> Vec<String> {
    select_ids(app_states, |entry| entry_pid(entry) == Some(pid as u64))
}

/// `AppStates` keys whose `ProcessID` is not a live pid — the
/// launch-side sweep selector. An entry whose `ProcessID` is missing
/// or unreadable counts as stale, matching upstream: none of them can
/// be "the previous session" a live host would crash-report against.
pub fn stale_ids(app_states: &Value, live: &BTreeSet<u32>) -> Vec<String> {
    select_ids(app_states, |entry| match entry_pid(entry) {
        Some(pid) => u32::try_from(pid)
            .ok()
            .is_none_or(|pid| !live.contains(&pid)),
        None => true,
    })
}

fn entry_pid(entry: &Value) -> Option<u64> {
    entry.get("ProcessID")?.as_u64()
}

fn select_ids(app_states: &Value, keep_stale: impl Fn(&Value) -> bool) -> Vec<String> {
    let Some(map) = app_states.as_object() else {
        return Vec::new();
    };
    let mut ids: Vec<String> = map
        .iter()
        .filter(|(_, entry)| keep_stale(entry))
        .map(|(id, _)| id.clone())
        .collect();
    ids.sort();
    ids
}

fn run_cmd(program: &str, args: &[String], until: Instant) -> Result<(), String> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args);
    child::output(&mut cmd, phase_until(until, PROBE_TIMEOUT))
        .map_err(|e| format!("{program}: {e}"))
        .and_then(|out| {
            out.status
                .success()
                .then_some(())
                .ok_or_else(|| format!("{program} exited {:?}", out.status.code()))
        })
}

/// The shared `defaults export` → `plutil` JSON → filter → `plutil` →
/// `defaults import` dance behind both hooks. `select` names the
/// `AppStates` keys to delete; everything else in the domain is written
/// back untouched.
fn edit_domain(
    domain: &str,
    preferences_dir: &Path,
    work_dir: &Path,
    select: impl Fn(&Value) -> Vec<String>,
    until: Instant,
) -> Result<Edit, String> {
    if !preferences_dir.join(format!("{domain}.plist")).is_file() {
        return Ok(Edit::Absent);
    }
    let exported = work_dir.join("domain.plist");
    let json_path = work_dir.join("domain.json");
    let updated_json = work_dir.join("domain-updated.json");
    let updated_plist = work_dir.join("domain-updated.plist");

    run_cmd(
        "defaults",
        &[
            "export".into(),
            domain.into(),
            exported.to_string_lossy().into(),
        ],
        until,
    )?;
    run_cmd(
        "plutil",
        &[
            "-convert".into(),
            "json".into(),
            "-o".into(),
            json_path.to_string_lossy().into(),
            exported.to_string_lossy().into(),
        ],
        until,
    )?;
    let document: Value = serde_json::from_slice(
        &std::fs::read(&json_path).map_err(|e| format!("read {}: {e}", json_path.display()))?,
    )
    .map_err(|e| format!("parse {}: {e}", json_path.display()))?;
    let Some(app_states) = document.get("AppStates") else {
        return Ok(Edit::Absent);
    };
    let removed = select(app_states);
    if removed.is_empty() {
        return Ok(Edit::Absent);
    }
    let mut document = document;
    if let Some(map) = document.get_mut("AppStates").and_then(Value::as_object_mut) {
        for id in &removed {
            map.remove(id);
        }
    }
    std::fs::write(
        &updated_json,
        serde_json::to_vec(&document).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("write {}: {e}", updated_json.display()))?;
    run_cmd(
        "plutil",
        &[
            "-convert".into(),
            "xml1".into(),
            "-o".into(),
            updated_plist.to_string_lossy().into(),
            updated_json.to_string_lossy().into(),
        ],
        until,
    )?;
    run_cmd(
        "defaults",
        &[
            "import".into(),
            domain.into(),
            updated_plist.to_string_lossy().into(),
        ],
        until,
    )?;
    Ok(Edit::Edited(removed.len()))
}

fn with_work_dir<T>(f: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    let work = unique_tmp_dir(&tmp_dir(), "aepic-appstate");
    std::fs::create_dir_all(&work).map_err(|e| format!("create {}: {e}", work.display()))?;
    let result = f(&work);
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// Removes every `AppStates` entry belonging to the dead session `pid`.
/// Best-effort: callers report the outcome, nothing here throws for a
/// missing domain, key, or unreadable plist beyond `Err` detail.
pub fn scrub_pid(pid: u32, until: Instant) -> Result<Edit, String> {
    with_work_dir(|work| {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("HOME is not set")?;
        edit_domain(
            DOMAIN,
            &home.join("Library/Preferences"),
            work,
            |app_states| session_ids(app_states, pid),
            until,
        )
    })
}

/// Removes every `AppStates` entry whose `ProcessID` is not a live AE
/// session — the launch-side sweep. `live` must be the process census
/// of running After Effects mains; when the census cannot be read the
/// caller must not call this at all, because liveness is unproven.
pub fn sweep_stale(live: &BTreeSet<u32>, until: Instant) -> Result<Edit, String> {
    with_work_dir(|work| {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("HOME is not set")?;
        edit_domain(
            DOMAIN,
            &home.join("Library/Preferences"),
            work,
            |app_states| stale_ids(app_states, live),
            until,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn session_ids_selects_only_matching_pid() {
        let states = json!({
            "a": {"ProcessID": 100, "Other": 1},
            "b": {"ProcessID": 200},
            "c": {"NoPid": true},
            "d": "not-an-object",
        });
        assert_eq!(session_ids(&states, 200), vec!["b".to_string()]);
        assert!(session_ids(&states, 300).is_empty());
        assert!(session_ids(&Value::Null, 1).is_empty());
    }

    #[test]
    fn stale_ids_removes_dead_and_unreadable_pids() {
        let states = json!({
            "live": {"ProcessID": 100},
            "dead": {"ProcessID": 999},
            "missing": {"Foo": 1},
            "stringpid": {"ProcessID": "42"},
        });
        let live: BTreeSet<u32> = [100].into_iter().collect();
        assert_eq!(
            stale_ids(&states, &live),
            vec![
                "dead".to_string(),
                "missing".to_string(),
                "stringpid".to_string()
            ]
        );
    }

    /// Real `defaults`/`plutil` round-trip on a scratch domain — the
    /// export → JSON → filter → import path is the part most likely to
    /// break on a real machine, so it is exercised for real on macOS.
    /// The scratch domain lives in the real preferences directory under
    /// a test-only name and is deleted afterwards.
    #[cfg(target_os = "macos")]
    #[test]
    fn edit_domain_round_trips_on_scratch_domain() {
        let until = Instant::now() + std::time::Duration::from_secs(30);
        let domain = "aepic.test.appstates";
        let work = unique_tmp_dir(&tmp_dir(), "aepic-appstate-test");
        std::fs::create_dir_all(&work).unwrap();
        let plist = work.join("seed.plist");
        std::fs::write(
            &plist,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>AppStates</key><dict>
  <key>keep</key><dict><key>ProcessID</key><integer>424242</integer></dict>
  <key>drop</key><dict><key>ProcessID</key><integer>777</integer></dict>
</dict>
<key>OtherKey</key><string>untouched</string>
</dict></plist>"#,
        )
        .unwrap();
        assert!(run_cmd(
            "defaults",
            &[
                "import".into(),
                domain.into(),
                plist.to_string_lossy().into()
            ],
            until,
        )
        .is_ok());

        // The existence pre-check reads `preferences_dir`; the real
        // domain file lives under the real HOME, so point the check at
        // a directory containing a copy of the seed plist.
        let prefs = work.join("prefs");
        std::fs::create_dir_all(&prefs).unwrap();
        std::fs::copy(&plist, prefs.join(format!("{domain}.plist"))).unwrap();

        let edit = edit_domain(
            domain,
            &prefs,
            &work,
            |states| session_ids(states, 777),
            until,
        );
        assert_eq!(edit, Ok(Edit::Edited(1)));

        // Read the domain back through the same export → JSON path and
        // confirm only `drop` was removed; everything else is untouched.
        let exported = work.join("verify.plist");
        assert!(run_cmd(
            "defaults",
            &[
                "export".into(),
                domain.into(),
                exported.to_string_lossy().into()
            ],
            until,
        )
        .is_ok());
        let json_path = work.join("verify.json");
        assert!(run_cmd(
            "plutil",
            &[
                "-convert".into(),
                "json".into(),
                "-o".into(),
                json_path.to_string_lossy().into(),
                exported.to_string_lossy().into(),
            ],
            until,
        )
        .is_ok());
        let doc: Value = serde_json::from_slice(&std::fs::read(&json_path).unwrap()).unwrap();
        let states = doc.get("AppStates").unwrap();
        assert!(states.get("drop").is_none());
        assert!(states.get("keep").is_some());
        assert_eq!(doc["OtherKey"], json!("untouched"));

        assert!(run_cmd("defaults", &["delete".into(), domain.into()], until,).is_ok());
        let _ = std::fs::remove_dir_all(&work);
    }
}
