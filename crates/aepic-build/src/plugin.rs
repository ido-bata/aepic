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

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("aepic-fp-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scripts/nested")).unwrap();
        std::fs::write(
            dir.join("aepic.toml"),
            "[plugin]\nname = \"T\"\nmatch_name = \"AEpic_T\"\nidentifier = \"com.example.t\"\n\n[scripts]\nentry = \"scripts/ae.ts\"\n",
        )
        .unwrap();
        std::fs::write(dir.join("scripts/ae.ts"), "export function ping() {}").unwrap();
        std::fs::write(dir.join("scripts/nested/deep.ts"), "export var x = 1").unwrap();
        dir
    }

    #[test]
    fn fingerprint_is_deterministic_and_sensitive() {
        let dir = fixture("det");
        let a = inputs_fingerprint(&dir).unwrap();
        assert_eq!(a, inputs_fingerprint(&dir).unwrap());
        assert_eq!(a.len(), 16);

        // Script content change → different fingerprint.
        std::fs::write(dir.join("scripts/ae.ts"), "export function pong() {}").unwrap();
        assert_ne!(a, inputs_fingerprint(&dir).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fingerprint_covers_nested_files_and_config() {
        let dir = fixture("cov");
        let a = inputs_fingerprint(&dir).unwrap();

        // Nested script file is part of the input set.
        std::fs::write(dir.join("scripts/nested/deep.ts"), "export var x = 2").unwrap();
        assert_ne!(a, inputs_fingerprint(&dir).unwrap());

        // aepic.toml change → different fingerprint.
        std::fs::write(dir.join("scripts/nested/deep.ts"), "export var x = 1").unwrap();
        let b = inputs_fingerprint(&dir).unwrap();
        assert_eq!(a, b);
        let toml = std::fs::read_to_string(dir.join("aepic.toml")).unwrap();
        std::fs::write(dir.join("aepic.toml"), toml.replace("AEpic_T", "AEpic_U")).unwrap();
        assert_ne!(b, inputs_fingerprint(&dir).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fingerprint_ignores_files_outside_scripts_dir() {
        let dir = fixture("scope");
        let a = inputs_fingerprint(&dir).unwrap();
        std::fs::write(dir.join("README.md"), "unrelated").unwrap();
        assert_eq!(a, inputs_fingerprint(&dir).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
