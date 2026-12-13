//! Framework-owned build-script surface.
//!
//! A generated plugin's `build.rs` is a thin shell: it calls
//! [`emit`] and prints the returned cargo directives. Everything else —
//! `aepic.toml` validation, config codegen, the TypeScript bridge
//! pipeline, and the `plugin-bundle` link flag — lives here so plugin
//! projects never contain build internals.

use std::path::Path;

/// Run the full plugin build pipeline for `project_dir` and return the
/// cargo directives the caller's `build.rs` must print, one per line.
///
/// Covers: `aepic.toml` load + validation, `src/generated/config.rs`
/// codegen, the scripts pipeline (`scripts::generate`), `rerun-if-*`
/// directives, and `-Wl,-bundle` when the `plugin-bundle` feature is
/// enabled (read from the `CARGO_FEATURE_*` env of the calling crate).
pub fn emit(project_dir: &Path) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();

    if std::env::var_os("CARGO_FEATURE_PLUGIN_BUNDLE").is_some() {
        #[cfg(target_os = "macos")]
        lines.push("cargo:rustc-link-arg=-Wl,-bundle".to_string());
    }

    let cfg = crate::project::load(project_dir).map_err(|e| format!("invalid aepic.toml: {e}"))?;
    crate::project::write_config(project_dir, &cfg)
        .map_err(|e| format!("aepic config codegen failed: {e}"))?;
    crate::scripts::generate(project_dir, &cfg.scripts_entry).map_err(|e| {
        format!("aepic scripts pipeline failed: {e}\n(hint: install node deps first: bun install)")
    })?;

    // Record the input fingerprint so toolchain-less fallback build
    // scripts can prove `src/generated/` still matches its sources.
    let gen = project_dir.join("src/generated");
    std::fs::create_dir_all(&gen).map_err(|e| format!("create {}: {e}", gen.display()))?;
    let fingerprint = inputs_fingerprint(project_dir)?;
    std::fs::write(gen.join("fingerprint.txt"), format!("{fingerprint}\n"))
        .map_err(|e| format!("write fingerprint: {e}"))?;

    lines.push("cargo:rerun-if-changed=aepic.toml".to_string());
    lines.push("cargo:rerun-if-changed=scripts".to_string());
    lines.push("cargo:rerun-if-changed=build.rs".to_string());
    Ok(lines)
}

/// Fingerprint of the codegen inputs: `aepic.toml` plus every file under
/// the scripts entry's directory (recursively, sorted by path).
///
/// `emit` writes it to `src/generated/fingerprint.txt`. A build script
/// that falls back to a committed `src/generated/` snapshot (no Node
/// toolchain) must recompute this and compare, so a stale snapshot can
/// never be reused silently after `scripts/` or `aepic.toml` change.
pub fn inputs_fingerprint(project_dir: &Path) -> Result<String, String> {
    let cfg = crate::project::load(project_dir).map_err(|e| format!("invalid aepic.toml: {e}"))?;
    let mut inputs = vec![project_dir.join("aepic.toml")];
    let entry = project_dir.join(&cfg.scripts_entry);
    let dir = entry
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| project_dir.join("scripts"));
    collect_files(&dir, &mut inputs)?;
    inputs.sort();
    inputs.dedup();

    // FNV-1a 64: deterministic across runs and platforms, no deps.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for path in &inputs {
        let rel = path.strip_prefix(project_dir).unwrap_or(path);
        mix(rel.to_string_lossy().as_bytes());
        mix(&[0]);
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        mix(&bytes);
        mix(&[0]);
    }
    Ok(format!("{hash:016x}"))
}

fn collect_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), String> {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}
