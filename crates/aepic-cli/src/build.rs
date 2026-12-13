//! `aepic build [--install] [--e2e] [--release]` — full plugin build:
//! TS pipeline (via build.rs) → cargo → `.bundle` assembly → ad-hoc
//! sign → optional install into the user AE plug-in directory.

use std::path::PathBuf;
use std::process::{Command, ExitCode};

use aepic_build::bundle::{self, BundleSpec};
use aepic_build::pipl::PiplSpec;

use crate::project::ProjectConfig;

const USAGE: &str = "\
Usage: aepic build [--install] [--e2e] [--release] [--plugins-dir <dir>]

Builds the plugin in the current project (aepic.toml + Cargo.toml):
runs the TypeScript pipeline through build.rs, compiles the cdylib,
assembles and signs the .bundle, and optionally installs it.
";

pub fn run(args: &[String]) -> ExitCode {
    let mut install = false;
    let mut e2e = false;
    let mut release = false;
    let mut plugins_dir: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--install" => install = true,
            "--e2e" => e2e = true,
            "--release" => release = true,
            "--plugins-dir" => {
                i += 1;
                match args.get(i) {
                    Some(v) if !v.starts_with('-') => plugins_dir = Some(PathBuf::from(v)),
                    _ => {
                        eprintln!("error: --plugins-dir requires a directory path\n\n{USAGE}");
                        return ExitCode::from(2);
                    }
                }
            }
            "-h" | "--help" | "help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("error: unknown option '{other}'\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    // A release artifact must never carry the e2e test boundary; the
    // two feature sets are mutually exclusive so a distributable build
    // cannot accidentally ship the protocol.
    if release && e2e {
        eprintln!("error: --release and --e2e are mutually exclusive\n\n{USAGE}");
        return ExitCode::from(2);
    }

    let cfg = match ProjectConfig::load(std::path::Path::new(".")) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    match execute(&cfg, install, e2e, release, plugins_dir) {
        Ok(bundle_path) => {
            println!("assembled {}", bundle_path.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Path of the executable inside the bundle `install` would place in
/// the resolved plug-in dir — used by `aepic test` to fingerprint the
/// installed build for the E2E ready-marker check.
pub fn installed_exe_path(cfg: &ProjectConfig, plugins_dir: Option<PathBuf>) -> Option<PathBuf> {
    let dir = plugins_dir
        .or_else(|| cfg.ae_plugins_dir.clone())
        .or_else(bundle::default_plugins_dir)?;
    Some(
        dir.join(format!("{}.bundle", cfg.plugin_name))
            .join("Contents/MacOS")
            .join(cfg.crate_name.replace('-', "_")),
    )
}

/// Maps a semver `x.y.z` (any `-pre`/`+build` suffix ignored) onto the
/// PiPL `vers` LongInt `major<<16 | minor<<8 | patch`. Components that
/// cannot be represented fall back to the 1.0.0 default.
fn pipl_version(version: &str) -> u32 {
    let core = version.split(['-', '+']).next().unwrap_or("");
    let mut parts = core.split('.').map(|p| p.parse::<u32>().ok());
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Some(maj)), Some(Some(min)), Some(Some(pat)))
            if maj <= 0xffff && min <= 0xff && pat <= 0xff =>
        {
            (maj << 16) | (min << 8) | pat
        }
        _ => PiplSpec::default().version,
    }
}

/// Build + assemble + optionally install; returns the bundle path.
/// Shared by `aepic build` and `aepic test --e2e`.
pub fn execute(
    cfg: &ProjectConfig,
    install: bool,
    e2e: bool,
    release: bool,
    plugins_dir: Option<PathBuf>,
) -> Result<PathBuf, String> {
    let mut features = vec!["plugin-bundle".to_string()];
    if e2e {
        features.push("e2e".to_string());
    }
    let mut cmd = Command::new("cargo");
    cmd.arg("build")
        .arg("--features")
        .arg(features.join(","))
        .current_dir(&cfg.dir);
    if release {
        cmd.arg("--release");
    }
    let status = cmd
        .status()
        .map_err(|e| format!("failed to spawn cargo: {e}"))?;
    if !status.success() {
        return Err("cargo build failed".into());
    }

    let profile = if release { "release" } else { "debug" };
    let bin = cfg.cdylib_path(profile);
    if !bin.is_file() {
        return Err(format!("cdylib not found at {}", bin.display()));
    }

    // Distribution contract: a non-e2e build must contain no test
    // boundary. Fail before assembly rather than after install.
    if !e2e {
        bundle::check_release_boundary(&bin)?;
    }

    let bundle_spec = BundleSpec {
        bundle_name: format!("{}.bundle", cfg.plugin_name),
        executable_name: cfg.crate_name.replace('-', "_"),
        id: cfg.id.clone(),
        display_name: cfg.plugin_name.clone(),
        version: cfg.version.clone(),
    };
    let pipl_spec = PiplSpec {
        name: cfg.plugin_name.clone(),
        version: pipl_version(&cfg.version),
        entry_point: "AEGPEntryPointFunc".to_string(),
        ..Default::default()
    };

    let out_dir = cfg.dir.join("dist");
    let bundle_path =
        bundle::assemble(&bundle_spec, &pipl_spec, &bin, &out_dir).map_err(|e| e.to_string())?;
    if install {
        let dir = plugins_dir
            .or_else(|| cfg.ae_plugins_dir.clone())
            .or_else(bundle::default_plugins_dir)
            .ok_or("no home directory for default plug-in path")?;
        let dest = bundle::install(&bundle_path, &dir).map_err(|e| e.to_string())?;
        // Verify the installed executable is byte-identical to the
        // build output so a stale or partial install cannot fake a
        // later `aepic test --e2e` pass.
        let src_exe = bundle_path
            .join("Contents/MacOS")
            .join(&bundle_spec.executable_name);
        let dst_exe = dest
            .join("Contents/MacOS")
            .join(&bundle_spec.executable_name);
        let same = std::fs::read(&src_exe)
            .ok()
            .zip(std::fs::read(&dst_exe).ok())
            .is_some_and(|(a, b)| a == b);
        if !same {
            return Err(format!(
                "installed executable at {} does not match the build output",
                dst_exe.display()
            ));
        }
        println!("installed {}", dest.display());
    }
    Ok(bundle_path)
}

#[cfg(test)]
mod tests {
    use super::pipl_version;

    #[test]
    fn pipl_version_encodes_semver() {
        assert_eq!(pipl_version("0.1.0"), 0x0000_0100);
        assert_eq!(pipl_version("1.2.3"), 0x0001_0203);
        assert_eq!(pipl_version("2.0.0-rc.1"), 0x0002_0000);
        assert_eq!(pipl_version("1.2.3+build"), 0x0001_0203);
        // Unrepresentable components fall back to the 1.0.0 default.
        assert_eq!(pipl_version("1.2.300"), 0x0001_0000);
        assert_eq!(pipl_version("99999.0.0"), 0x0001_0000);
    }
}
