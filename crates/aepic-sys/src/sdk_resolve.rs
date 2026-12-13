// Local After Effects SDK resolution shared by `aepic-sys` (build time)
// and `aepic-cli` (runtime diagnostics).
//
// Resolution order is fixed by ADR-0003:
//   1. `AESDK_ROOT`
//   2. `~/.config/aepic/config.toml` -> `[sdk] after_effects`
//   3. `~/Downloads/AfterEffectsSDK*` auto-detection

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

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

/// Headers that must exist for the bindgen step to be meaningful.
pub const REQUIRED_HEADERS: &[&str] = &[
    "AE_GeneralPlug.h",
    "AE_GeneralPlugPanels.h",
    "A.h",
    "SP/SPBasic.h",
];

/// Candidate SDK roots in priority order (may contain non-existent paths).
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
/// Intentionally dependency-free; resolution only needs the one key.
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
                    let value = toml_string_value(rest.trim());
                    if !value.is_empty() {
                        return Some(value.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Extracts a TOML basic (`"..."`) or literal (`'...'`) string value,
/// ignoring anything after the closing quote (inline comments). Bare
/// values fall back to `#`-comment stripping.
fn toml_string_value(raw: &str) -> String {
    for quote in ['"', '\''] {
        if let Some(rest) = raw.strip_prefix(quote) {
            return rest
                .find(quote)
                .map(|end| &rest[..end])
                .unwrap_or(rest)
                .to_string();
        }
    }
    raw.split('#').next().unwrap_or("").trim().to_string()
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
    fn handles_inline_comments_and_literal_strings() {
        let toml = "[sdk]\nafter_effects = \"/opt/sdk # dir\" # note\n";
        assert_eq!(
            extract_after_effects_path(toml).as_deref(),
            Some("/opt/sdk # dir")
        );
        let toml = "[sdk]\nafter_effects = '/opt/lit' # note\n";
        assert_eq!(
            extract_after_effects_path(toml).as_deref(),
            Some("/opt/lit")
        );
    }
}
