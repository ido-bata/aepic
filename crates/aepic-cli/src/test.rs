//! `aepic test --unit | --e2e` — verification entry points.
//!
//! `--unit` runs `cargo test` (the build.rs TS pipeline is part of the
//! build, so typecheck + stub generation are covered). `--e2e` builds
//! with the `e2e` feature, installs the bundle, launches After Effects
//! in the background (`open -g`, no focus steal), then runs the
//! project's `tests/smoke.mjs` protocol assertions.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use crate::project::ProjectConfig;

const USAGE: &str = "\
Usage: aepic test --unit | --e2e

  --unit   cargo test (includes the TS pipeline via build.rs)
  --e2e    build+install an e2e plugin, launch AE, run tests/smoke.mjs
";

pub fn run(args: &[String]) -> ExitCode {
    let mode = match args.first().map(String::as_str) {
        Some("--unit") => Mode::Unit,
        Some("--e2e") => Mode::E2e,
        Some("-h") | Some("--help") | Some("help") | None => {
            print!("{USAGE}");
            return if args.is_empty() {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            };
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
    // 1. Build + install the e2e-featured plugin.
    if let Err(e) = crate::build::execute(cfg, true, true, false, None) {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }

    // 2. Ensure AE is running; launch in the background so the test
    //    never steals focus (`open -g`).
    let Some(ae_app) = find_after_effects() else {
        eprintln!("error: no After Effects install found in /Applications");
        return ExitCode::FAILURE;
    };
    if !ae_running() {
        println!("launching {} (background)", ae_app.display());
        disable_app_nap(&ae_app);
        let ok = Command::new("open")
            .arg("-g")
            .arg(&ae_app)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            eprintln!("error: failed to launch After Effects");
            return ExitCode::FAILURE;
        }
    }

    // 3. Clear stale protocol files, then wait for the e2e plugin to
    //    signal readiness (panel created + polling). AE launch, plugin
    //    load, and any startup dialog all happen before this point.
    let trigger = trigger_path();
    let result = result_path();
    let ready = ready_path();
    let _ = std::fs::remove_file(&trigger);
    let _ = std::fs::remove_file(&result);
    let _ = std::fs::remove_file(&ready);
    if !wait_ready(&ready, Duration::from_secs(120)) {
        eprintln!("error: e2e plugin did not become ready within 120s");
        eprintln!("       AE may still be launching, showing a startup dialog, or running a non-e2e build");
        return ExitCode::FAILURE;
    }

    let script = cfg.dir.join("tests/smoke.mjs");
    if !script.is_file() {
        eprintln!("error: {} not found", script.display());
        return ExitCode::FAILURE;
    }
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

/// App Nap suspends the panel's protocol timer when AE sits hidden in
/// the background (`open -g`); opt the app out for the test session.
fn disable_app_nap(app: &Path) {
    let info = app.join("Contents/Info.plist");
    let Some(info) = info.to_str() else { return };
    let Ok(out) = Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", "Print :CFBundleIdentifier", info])
        .output()
    else {
        return;
    };
    let bundle_id = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if bundle_id.is_empty() {
        return;
    }
    let _ = Command::new("defaults")
        .args(["write", &bundle_id, "NSAppSleepDisabled", "-bool", "YES"])
        .status();
}

fn ae_running() -> bool {
    // Match the main executable only — crashpad/dynamiclink helpers
    // linger after the app quits and would fake a running instance.
    Command::new("pgrep")
        .args(["-f", "MacOS/After Effects"])
        .stdout(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Must match `aepic_panel::harness` defaults; AE_E2E_TRIGGER overrides
/// only when AE itself was launched with that env (rare).
fn trigger_path() -> PathBuf {
    std::env::var_os("AE_E2E_TRIGGER")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let tmp = std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into());
            PathBuf::from(tmp).join("aepic-e2e.trigger")
        })
}

fn result_path() -> PathBuf {
    let mut p = trigger_path().into_os_string();
    p.push(".result");
    PathBuf::from(p)
}

/// `<trigger>.ready` — written by the e2e plugin once its panel polls.
fn ready_path() -> PathBuf {
    let mut p = trigger_path().into_os_string();
    p.push(".ready");
    PathBuf::from(p)
}

fn wait_ready(path: &Path, timeout: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if path.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    false
}
