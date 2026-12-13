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

    lines.push("cargo:rerun-if-changed=aepic.toml".to_string());
    lines.push("cargo:rerun-if-changed=scripts".to_string());
    lines.push("cargo:rerun-if-changed=build.rs".to_string());
    Ok(lines)
}
