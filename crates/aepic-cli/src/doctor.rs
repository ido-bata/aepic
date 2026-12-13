//! `aepic doctor` — environment diagnostics.
//!
//! Reports what the local machine can provide for SDK-dependent builds and
//! real-AE verification, without requiring any of it to be present. Exit code
//! is non-zero when a *required-for-native-build* item is missing, so CI and
//! agents can gate on it; informational items never fail the command.

use std::path::PathBuf;
use std::process::{Command, ExitCode};

use aepic_sys::sdk_resolve as sdk;

pub fn run() -> ExitCode {
    let mut failures = 0;

    println!("aepic doctor");
    println!("==============\n");

    // --- AE SDK -----------------------------------------------------------
    println!("[AE SDK]");
    match sdk::resolve() {
        Some(loc) => {
            println!("  root:   {}", loc.root.display());
            println!("  source: {}", source_label(&loc.source));
            let missing = sdk::missing_headers(&loc.root);
            if missing.is_empty() {
                println!("  headers: all required headers present");
            } else {
                println!("  headers: MISSING {}", missing.join(", "));
                failures += 1;
            }
        }
        None => {
            println!("  status: NOT FOUND");
            println!("  looked:  AESDK_ROOT, ~/.config/aepic/config.toml [sdk] after_effects,");
            println!("           ~/Downloads/AfterEffectsSDK*");
            println!("  action:  Download the After Effects SDK from the Adobe developer site,");
            println!("           then set AESDK_ROOT or write ~/.config/aepic/config.toml:");
            println!("             [sdk]");
            println!("             after_effects = \"/path/to/AfterEffectsSDK_xxxx\"");
            failures += 1;
        }
    }
    println!();

    // --- After Effects install ---------------------------------------------
    println!("[After Effects]");
    let ae = find_after_effects();
    match ae {
        Some(p) => println!("  found: {}", p.display()),
        None => println!(
            "  status: NOT FOUND (required only for `aepic test --e2e` / real-device checks)"
        ),
    }
    println!();

    // --- Helper tooling ------------------------------------------------------
    println!("[Tooling]");
    for tool in ["cargo", "rustc", "bun", "node", "ae-a8n", "ae-devtools"] {
        match Command::new(tool).arg("--version").output() {
            Ok(out) if out.status.success() => {
                let v = String::from_utf8_lossy(&out.stdout);
                println!("  {tool:<12} {}", v.lines().next().unwrap_or("").trim());
            }
            _ => println!("  {tool:<12} not found"),
        }
    }
    println!();

    if failures > 0 {
        println!(
            "doctor: {} required item(s) missing — SDK-dependent builds will fail",
            failures
        );
        ExitCode::FAILURE
    } else {
        println!("doctor: OK");
        ExitCode::SUCCESS
    }
}

fn source_label(source: &sdk::SdkSource) -> &'static str {
    use sdk::SdkSource::*;
    match source {
        EnvVar => "AESDK_ROOT",
        ConfigFile => "~/.config/aepic/config.toml",
        AutoDetected => "auto-detected",
    }
}

fn find_after_effects() -> Option<PathBuf> {
    let apps = PathBuf::from("/Applications");
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(&apps)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("Adobe After Effects"))
        })
        .collect();
    candidates.sort();
    candidates.into_iter().next()
}
