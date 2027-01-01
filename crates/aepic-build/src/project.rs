//! `aepic.toml` — the project's single configuration source.
//!
//! [`ProjectFile::load`] parses and strictly validates the file: every
//! schema key must be consumed by the toolchain and every unsupported
//! value is rejected instead of silently ignored. The same parsed config
//! feeds both sides of the contract:
//!
//! - `aepic build` / `aepic test` (via `aepic-cli`) derive the bundle
//!   name, PiPL metadata, `CFBundleIdentifier`, and install directory.
//! - the generated plugin's `build.rs` calls [`write_config`] to emit
//!   `src/generated/config.rs`, so plugin identity, the AEGP match name,
//!   and panel defaults compiled into the binary come from the same file.
//!
//! Editing `aepic.toml` and rebuilding is the only supported way to change
//! plugin identity; the Rust sources never carry a second copy.

use std::path::{Path, PathBuf};

/// Validated `aepic.toml` contents.
#[derive(Debug, Clone)]
pub struct ProjectFile {
    /// `[plugin] name` — display name (PiPL `name`, bundle display name).
    pub plugin_name: String,
    /// `[plugin] match_name` — AEGP match name used for panel
    /// registration, visibility toggles, and the `$$$/AE/AEGP/Name/`
    /// resource pairing.
    pub match_name: String,
    /// `[plugin] identifier` — `CFBundleIdentifier` (reverse-DNS style).
    pub id: String,
    /// `[plugin] version` — `CFBundleVersion`/`CFBundleShortVersionString`.
    pub version: String,
    /// `[panel] title` — Window-menu command text and in-panel header.
    /// Defaults to `plugin_name`.
    pub panel_title: String,
    /// `[panel] default_size` — initial panel size and snap size.
    pub default_size: (u32, u32),
    /// `[scripts] entry` — TypeScript entry consumed by the bridge
    /// pipeline (e.g. `scripts/ae.ts`).
    pub scripts_entry: String,
    /// `[dev] ae_plugins_dir` raw value: `None` means `"auto"` (the
    /// user-level MediaCore directory); `Some(path)` is a user override.
    pub ae_plugins_dir: Option<String>,
}

const TOP_LEVEL_KEYS: &[&str] = &["plugin", "panel", "scripts", "dev"];
const PLUGIN_KEYS: &[&str] = &["name", "match_name", "identifier", "version"];
const PANEL_KEYS: &[&str] = &["title", "menu", "default_size"];
const SCRIPTS_KEYS: &[&str] = &["entry", "target"];
const DEV_KEYS: &[&str] = &["ae_plugins_dir"];

/// Only menu AE's AEGP panel suite can host panels under in v0.1.0.
const SUPPORTED_PANEL_MENU: &str = "Window";
/// Only ExtendScript target the bridge pipeline emits in v0.1.0.
const SUPPORTED_SCRIPTS_TARGET: &str = "es3";
const DEFAULT_SCRIPTS_ENTRY: &str = "scripts/ae.ts";
const DEFAULT_PANEL_SIZE: (u32, u32) = (320, 480);
/// PiPL `name`/`catg` are Pascal strings (255-byte payload max).
const MAX_PIPL_FIELD_BYTES: usize = 255;

/// Loads and validates `<dir>/aepic.toml`.
pub fn load(dir: &Path) -> Result<ProjectFile, String> {
    let dir = dir
        .canonicalize()
        .map_err(|e| format!("project dir: {e}"))?;
    let text = std::fs::read_to_string(dir.join("aepic.toml"))
        .map_err(|_| format!("no aepic.toml in {}", dir.display()))?;
    let doc: toml::Value = toml::from_str(&text).map_err(|e| format!("aepic.toml: {e}"))?;
    let root = doc
        .as_table()
        .ok_or("aepic.toml: top level must be a table")?;
    reject_unknown_keys(root, TOP_LEVEL_KEYS, "")?;

    let plugin = root
        .get("plugin")
        .and_then(toml::Value::as_table)
        .ok_or("aepic.toml: missing [plugin] table")?;
    reject_unknown_keys(plugin, PLUGIN_KEYS, "plugin")?;
    let plugin_name = required_str(plugin, "plugin", "name")?;
    check_display_name(&plugin_name, "plugin.name")?;
    let match_name = required_str(plugin, "plugin", "match_name")?;
    check_match_name(&match_name)?;
    let id = required_str(plugin, "plugin", "identifier")?;
    check_id(&id)?;
    let version = plugin
        .get("version")
        .and_then(toml::Value::as_str)
        .unwrap_or("0.1.0")
        .to_string();
    check_version(&version)?;

    let (panel_title, default_size) = match root.get("panel").and_then(toml::Value::as_table) {
        Some(panel) => {
            reject_unknown_keys(panel, PANEL_KEYS, "panel")?;
            if let Some(menu) = panel.get("menu") {
                let menu = menu
                    .as_str()
                    .ok_or("aepic.toml: panel.menu must be a string")?;
                if menu != SUPPORTED_PANEL_MENU {
                    return Err(format!(
                        "aepic.toml: panel.menu `{menu}` is not supported; \
                             only `{SUPPORTED_PANEL_MENU}` is available in v0.1.0"
                    ));
                }
            }
            let size = match panel.get("default_size") {
                Some(v) => parse_default_size(v)?,
                None => DEFAULT_PANEL_SIZE,
            };
            let title = match panel.get("title") {
                Some(v) => {
                    let title = v
                        .as_str()
                        .ok_or("aepic.toml: panel.title must be a string")?;
                    check_display_name(title, "panel.title")?;
                    title.to_string()
                }
                None => plugin_name.clone(),
            };
            (title, size)
        }
        None => (plugin_name.clone(), DEFAULT_PANEL_SIZE),
    };

    let scripts_entry = match root.get("scripts").and_then(toml::Value::as_table) {
        Some(scripts) => {
            reject_unknown_keys(scripts, SCRIPTS_KEYS, "scripts")?;
            if let Some(target) = scripts.get("target") {
                let target = target
                    .as_str()
                    .ok_or("aepic.toml: scripts.target must be a string")?;
                if target != SUPPORTED_SCRIPTS_TARGET {
                    return Err(format!(
                        "aepic.toml: scripts.target `{target}` is not supported; \
                         only `{SUPPORTED_SCRIPTS_TARGET}` is available in v0.1.0"
                    ));
                }
            }
            scripts
                .get("entry")
                .and_then(toml::Value::as_str)
                .unwrap_or(DEFAULT_SCRIPTS_ENTRY)
                .to_string()
        }
        None => DEFAULT_SCRIPTS_ENTRY.to_string(),
    };
    check_relative_file(&dir, &scripts_entry, "scripts.entry")?;

    let ae_plugins_dir = match root.get("dev").and_then(toml::Value::as_table) {
        Some(dev) => {
            reject_unknown_keys(dev, DEV_KEYS, "dev")?;
            match dev.get("ae_plugins_dir") {
                None => None,
                Some(v) => {
                    let s = v
                        .as_str()
                        .ok_or("aepic.toml: dev.ae_plugins_dir must be a string")?;
                    if s == "auto" {
                        None
                    } else if s.is_empty() {
                        return Err(
                            "aepic.toml: dev.ae_plugins_dir must be \"auto\" or a path".into()
                        );
                    } else {
                        Some(s.to_string())
                    }
                }
            }
        }
        None => None,
    };

    Ok(ProjectFile {
        plugin_name,
        match_name,
        id,
        version,
        panel_title,
        default_size,
        scripts_entry,
        ae_plugins_dir,
    })
}

/// Emits `src/generated/config.rs` — the Rust constants the plugin
/// compiles in. Called from the generated project's `build.rs` after
/// [`load`] so the binary always reflects the current `aepic.toml`.
pub fn write_config(project_dir: &Path, cfg: &ProjectFile) -> Result<PathBuf, String> {
    let dir = project_dir
        .canonicalize()
        .map_err(|e| format!("project dir: {e}"))?;
    let out_dir = dir.join("src/generated");
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("src/generated: {e}"))?;
    let out = out_dir.join("config.rs");

    let name_z = format!("$$$/AE/AEGP/Name/{}={}\0", cfg.match_name, cfg.plugin_name);
    let match_z = format!("{}\0", cfg.match_name);
    let src = format!(
        "//! Generated from `aepic.toml` by aepic-build — do not edit.\n\
         //! Regenerated on every build; change `aepic.toml` instead.\n\n\
         pub const PLUGIN_NAME: &str = {};\n\
         pub const PLUGIN_MATCH_NAME: &str = {};\n\
         pub const PLUGIN_ID: &str = {};\n\
         pub const PLUGIN_VERSION: &str = {};\n\
         pub const PANEL_TITLE: &str = {};\n\
         pub const PANEL_DEFAULT_WIDTH: u32 = {};\n\
         pub const PANEL_DEFAULT_HEIGHT: u32 = {};\n\
         pub const PLUGIN_NAME_Z: &[u8] = {};\n\
         pub const PLUGIN_MATCH_NAME_Z: &[u8] = {};\n",
        rust_str(&cfg.plugin_name),
        rust_str(&cfg.match_name),
        rust_str(&cfg.id),
        rust_str(&cfg.version),
        rust_str(&cfg.panel_title),
        cfg.default_size.0,
        cfg.default_size.1,
        rust_bytes(&name_z),
        rust_bytes(&match_z),
    );
    std::fs::write(&out, src).map_err(|e| format!("write {}: {e}", out.display()))?;

    // `panel_view.rs` gives this plugin a unique Objective-C class name:
    // every bundle links its own `aepic-panel` copy, and a shared
    // `AepicPanelView` name collides at runtime when two aepic plugins
    // load into one AE process (issue #167). The name is derived from
    // the plugin name plus a hash of the canonical project path, so it
    // is stable across rebuilds and distinct across projects.
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&dir, &mut hasher);
    std::hash::Hash::hash(&cfg.plugin_name, &mut hasher);
    let hash = std::hash::Hasher::finish(&hasher);
    let sanitized: String = cfg
        .plugin_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    let objc_name = format!("AepicPanelView_{}_{:016x}", sanitized, hash);
    let view_out = out_dir.join("panel_view.rs");
    let view_src = format!(
        "//! Generated from `aepic.toml` by aepic-build — do not edit.\n\
         //! Regenerated on every build; the class name keeps this plugin's\n\
         //! `NSView` subclass distinct inside a shared AE process.\n\n\
         aepic_panel::define_panel_view!({});\n",
        rust_str(&objc_name),
    );
    std::fs::write(&view_out, view_src)
        .map_err(|e| format!("write {}: {e}", view_out.display()))?;

    Ok(out)
}

/// Convenience wrapper: load + emit in one call.
pub fn generate_config(project_dir: &Path) -> Result<PathBuf, String> {
    let cfg = load(project_dir)?;
    write_config(project_dir, &cfg)
}

fn reject_unknown_keys(
    table: &toml::map::Map<String, toml::Value>,
    allowed: &[&str],
    section: &str,
) -> Result<(), String> {
    for key in table.keys() {
        if !allowed.contains(&key.as_str()) {
            let section = if section.is_empty() {
                String::new()
            } else {
                format!("{section}.")
            };
            return Err(format!(
                "aepic.toml: unknown key `{section}{key}` (supported: {})",
                allowed.join(", ")
            ));
        }
    }
    Ok(())
}

fn required_str(
    table: &toml::map::Map<String, toml::Value>,
    section: &str,
    key: &str,
) -> Result<String, String> {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("aepic.toml: missing [{section}] {key} (string)"))
}

fn check_display_name(value: &str, field: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!("aepic.toml: {field} must not be empty"));
    }
    if value.len() > MAX_PIPL_FIELD_BYTES {
        return Err(format!(
            "aepic.toml: {field} is {} bytes; max is {MAX_PIPL_FIELD_BYTES}",
            value.len()
        ));
    }
    if value.chars().any(char::is_control) {
        return Err(format!(
            "aepic.toml: {field} must not contain control characters"
        ));
    }
    Ok(())
}

fn check_match_name(value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > MAX_PIPL_FIELD_BYTES
        || !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err("aepic.toml: plugin.match_name must be 1-255 chars of [A-Za-z0-9_]".into());
    }
    Ok(())
}

fn check_id(value: &str) -> Result<(), String> {
    let ok = !value.is_empty()
        && value.len() <= 255
        && value.contains('.')
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
        && value
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && value
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_alphanumeric());
    if !ok {
        return Err(
            "aepic.toml: plugin.identifier must be a reverse-DNS style id \
             (e.g. com.example.mytool): [A-Za-z0-9._-] containing a dot"
                .into(),
        );
    }
    Ok(())
}

fn check_version(value: &str) -> Result<(), String> {
    let core = value.split(['-', '+']).next().unwrap_or("");
    let parts: Vec<&str> = core.split('.').collect();
    let ok = parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    if !ok {
        return Err(format!(
            "aepic.toml: plugin.version `{value}` must look like 0.1.0"
        ));
    }
    Ok(())
}

fn parse_default_size(v: &toml::Value) -> Result<(u32, u32), String> {
    let arr = v
        .as_array()
        .ok_or("aepic.toml: panel.default_size must be [width, height]")?;
    if arr.len() != 2 {
        return Err("aepic.toml: panel.default_size must be [width, height]".into());
    }
    let dim = |i: usize| -> Result<u32, String> {
        let n = arr[i]
            .as_integer()
            .ok_or("aepic.toml: panel.default_size entries must be integers")?;
        if !(1..=4096).contains(&n) {
            return Err("aepic.toml: panel.default_size entries must be in 1..=4096".into());
        }
        Ok(n as u32)
    };
    Ok((dim(0)?, dim(1)?))
}

/// `scripts.entry` must stay inside the project and name a `.ts` file.
fn check_relative_file(dir: &Path, entry: &str, field: &str) -> Result<(), String> {
    let path = Path::new(entry);
    if path.is_absolute()
        || path
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(format!(
            "aepic.toml: {field} must be a project-relative path without `..`"
        ));
    }
    if path.extension().and_then(|e| e.to_str()) != Some("ts") {
        return Err(format!("aepic.toml: {field} must point to a .ts file"));
    }
    if !dir.join(path).is_file() {
        return Err(format!("aepic.toml: {field} `{entry}` does not exist"));
    }
    Ok(())
}

/// Rust string literal for arbitrary UTF-8 content.
fn rust_str(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Rust byte-string literal; non-ASCII-safe bytes become `\xNN`.
fn rust_bytes(value: &str) -> String {
    let mut out = String::with_capacity(value.len() * 4 + 3);
    out.push_str("b\"");
    for &b in value.as_bytes() {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'"' => out.push_str("\\\""),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\x{b:02x}")),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, toml_text: &str) {
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        std::fs::write(dir.join("scripts/ae.ts"), "export function ping() {}").unwrap();
        std::fs::write(dir.join("aepic.toml"), toml_text).unwrap();
    }

    const VALID: &str = r#"
[plugin]
name = "My Tool"
match_name = "AEpic_MyTool"
identifier = "com.example.mytool"
version = "0.1.0"

[panel]
title = "My Tool"
menu = "Window"
default_size = [400, 300]

[scripts]
entry = "scripts/ae.ts"
target = "es3"

[dev]
ae_plugins_dir = "auto"
"#;

    #[test]
    fn valid_config_loads() {
        let dir = std::env::temp_dir().join(format!("aepic-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write(&dir, VALID);
        let cfg = load(&dir).unwrap();
        assert_eq!(cfg.plugin_name, "My Tool");
        assert_eq!(cfg.match_name, "AEpic_MyTool");
        assert_eq!(cfg.id, "com.example.mytool");
        assert_eq!(cfg.panel_title, "My Tool");
        assert_eq!(cfg.default_size, (400, 300));
        assert_eq!(cfg.scripts_entry, "scripts/ae.ts");
        assert_eq!(cfg.ae_plugins_dir, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn defaults_apply() {
        let dir = std::env::temp_dir().join(format!("aepic-cfg-d-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write(
            &dir,
            r#"
[plugin]
name = "T"
match_name = "AEpic_T"
identifier = "com.example.t"
"#,
        );
        let cfg = load(&dir).unwrap();
        assert_eq!(cfg.panel_title, "T");
        assert_eq!(cfg.default_size, (320, 480));
        assert_eq!(cfg.version, "0.1.0");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_unknown_keys() {
        let dir = std::env::temp_dir().join(format!("aepic-cfg-u-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write(
            &dir,
            &VALID.replace("menu = \"Window\"", "menu = \"Window\"\nextra = 1"),
        );
        assert!(load(&dir).unwrap_err().contains("panel.extra"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_unsupported_values() {
        for (from, to) in [
            ("menu = \"Window\"", "menu = \"Dock\""),
            ("target = \"es3\"", "target = \"es5\""),
        ] {
            let dir =
                std::env::temp_dir().join(format!("aepic-cfg-x-{}-{}", std::process::id(), to));
            let _ = std::fs::remove_dir_all(&dir);
            write(&dir, &VALID.replace(from, to));
            assert!(load(&dir).is_err(), "expected rejection of {to}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn rejects_bad_identity() {
        for bad in [
            (
                "identifier = \"com.example.mytool\"",
                "identifier = \"no-dot\"",
            ),
            (
                "match_name = \"AEpic_MyTool\"",
                "match_name = \"has space\"",
            ),
            ("version = \"0.1.0\"", "version = \"latest\""),
        ]
        .into_iter()
        .enumerate()
        {
            let (i, (from, to)) = bad;
            let dir = std::env::temp_dir().join(format!("aepic-cfg-b-{}-{i}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            write(&dir, &VALID.replace(from, to));
            assert!(load(&dir).is_err(), "expected rejection of {to}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn rejects_missing_entry_and_parent_escape() {
        let dir = std::env::temp_dir().join(format!("aepic-cfg-e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write(&dir, &VALID.replace("scripts/ae.ts", "scripts/missing.ts"));
        assert!(load(&dir).unwrap_err().contains("does not exist"));

        write(
            &dir,
            &VALID.replace("entry = \"scripts/ae.ts\"", "entry = \"../ae.ts\""),
        );
        assert!(load(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_config_escapes_rust_literals() {
        let cfg = ProjectFile {
            plugin_name: "Quote \" Tool".into(),
            match_name: "AEpic_Quote".into(),
            id: "com.example.q".into(),
            version: "0.1.0".into(),
            panel_title: "Back\\slash".into(),
            default_size: (640, 480),
            scripts_entry: "scripts/ae.ts".into(),
            ae_plugins_dir: None,
        };
        let src = format!(
            "pub const A: &str = {};\npub const B: &str = {};\npub const C: &[u8] = {};\n",
            rust_str(&cfg.plugin_name),
            rust_str(&cfg.panel_title),
            rust_bytes("$$$/x=\"ツ\"\0"),
        );
        assert!(src.contains("\\\""));
        assert!(src.contains("\\\\"));
        assert!(src.contains("\\xe3\\x83\\x84"));
    }
}
