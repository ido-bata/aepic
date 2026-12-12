//! Local resolution of the Adobe After Effects SDK.
//!
//! The SDK is never bundled with aepic. It is resolved per machine from
//! `AESDK_ROOT`, `~/.config/aepic/config.toml`, or well-known install
//! locations, mirroring the contract documented in docs/architecture.md.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Headers required to generate the FFI bindings for the panel surface.
/// Keep this list minimal: every allowlisted header is one more symbol the
/// bindgen step must survive across SDK versions. Must stay in sync with
/// `aepic-sys`'s `REQUIRED_HEADERS` (src/sdk_resolve.rs).
pub const REQUIRED_HEADERS: &[&str] = &[
    "AE_GeneralPlug.h",
    "AE_GeneralPlugPanels.h",
    "A.h",
    "SP/SPBasic.h",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdkSource {
    EnvVar,
    ConfigFile,
    AutoDetected,
}

#[derive(Debug, Clone)]
pub struct SdkLocation {
    pub root: PathBuf,
    pub source: SdkSource,
}

/// Candidate SDK roots in priority order.
pub fn candidates() -> Vec<(SdkSource, PathBuf)> {
    let mut out = Vec::new();
    if let Ok(root) = env::var("AESDK_ROOT") {
        if !root.trim().is_empty() {
            out.push((SdkSource::EnvVar, PathBuf::from(root)));
        }
    }
    if let Some(path) = config_file_sdk_path() {
        out.push((SdkSource::ConfigFile, path));
    }
    if let Some(home) = dirs_home() {
        let downloads = home.join("Downloads");
        if let Ok(entries) = fs::read_dir(&downloads) {
            let mut found: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("AfterEffectsSDK"))
                })
                .collect();
            found.sort();
            for p in found {
                out.push((SdkSource::AutoDetected, p));
            }
        }
    }
    out
}

/// First candidate whose `Headers/` directory actually exists.
pub fn resolve() -> Option<SdkLocation> {
    candidates()
        .into_iter()
        .find(|(_, root)| root.join("Headers").is_dir())
        .map(|(source, root)| SdkLocation { root, source })
}

/// Missing required headers under `root/Headers`, if the SDK is present.
pub fn missing_headers(root: &Path) -> Vec<String> {
    let headers = root.join("Headers");
    REQUIRED_HEADERS
        .iter()
        .filter(|h| !headers.join(h).is_file())
        .map(|h| h.to_string())
        .collect()
}

fn config_file_sdk_path() -> Option<PathBuf> {
    let config = dirs_home()?.join(".config/aepic/config.toml");
    let text = fs::read_to_string(config).ok()?;
    extract_after_effects_path(&text).map(PathBuf::from)
}

/// Minimal TOML scan for `[sdk] after_effects = "..."`.
/// Intentionally dependency-free; `aepic doctor` only needs the one key.
fn extract_after_effects_path(toml: &str) -> Option<String> {
    let mut in_sdk = false;
    for line in toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_sdk = line == "[sdk]";
            continue;
        }
        if in_sdk {
            if let Some(rest) = line.strip_prefix("after_effects") {
                let rest = rest.trim_start();
                if let Some(rest) = rest.strip_prefix('=') {
                    let value = rest.trim().trim_matches('"');
                    if !value.is_empty() {
                        return Some(value.to_string());
                    }
                }
            }
        }
    }
    None
}

fn dirs_home() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sdk_path_from_config() {
        let toml = "[sdk]\nafter_effects = \"/opt/aesdk/AfterEffectsSDK/Examples\"\n";
        assert_eq!(
            extract_after_effects_path(toml).as_deref(),
            Some("/opt/aesdk/AfterEffectsSDK/Examples")
        );
    }

    #[test]
    fn ignores_other_sections() {
        let toml = "[other]\nafter_effects = \"/nope\"\n[sdk]\n# after_effects commented\n";
        assert_eq!(extract_after_effects_path(toml), None);
    }

    #[test]
    fn missing_headers_lists_absent_files() {
        let dir = env::temp_dir().join(format!("aepic-test-{}", std::process::id()));
        let headers = dir.join("Headers");
        fs::create_dir_all(&headers).unwrap();
        fs::write(headers.join("AE_GeneralPlug.h"), "").unwrap();
        let missing = missing_headers(&dir);
        assert!(!missing.contains(&"AE_GeneralPlug.h".to_string()));
        assert!(missing.contains(&"SP/SPBasic.h".to_string()));
        fs::remove_dir_all(&dir).ok();
    }
}
