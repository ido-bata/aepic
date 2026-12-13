//! `aepic.toml` loading — the project's durable config (spec §5.2).

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
#[allow(dead_code)] // fields consumed by later CLI surfaces (test/build flags)
pub struct ProjectConfig {
    pub dir: PathBuf,
    pub plugin_name: String,
    pub match_name: String,
    pub id: String,
    pub version: String,
    pub panel_title: String,
    pub scripts_entry: String,
    /// `dev.ae_plugins_dir`: "auto" or an explicit path.
    pub ae_plugins_dir: Option<PathBuf>,
    /// `[package] name` from Cargo.toml (cdylib file stem).
    pub crate_name: String,
}

impl ProjectConfig {
    /// Loads `aepic.toml` + `Cargo.toml` from `dir` (defaults to cwd).
    pub fn load(dir: &Path) -> Result<Self, String> {
        let dir = dir
            .canonicalize()
            .map_err(|e| format!("project dir: {e}"))?;
        let toml_path = dir.join("aepic.toml");
        let text = std::fs::read_to_string(&toml_path)
            .map_err(|_| format!("no aepic.toml in {}", dir.display()))?;
        let doc: toml::Value = toml::from_str(&text).map_err(|e| format!("aepic.toml: {e}"))?;

        let plugin = &doc["plugin"];
        let get = |table: &toml::Value, key: &str| -> Result<String, String> {
            table[key]
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("aepic.toml: missing [{key}]"))
        };
        let plugin_name = get(plugin, "name")?;
        let match_name = get(plugin, "match_name")?;
        let id = get(plugin, "identifier")?;
        let version = plugin["version"].as_str().unwrap_or("0.1.0").to_string();

        let panel = &doc["panel"];
        let panel_title = panel["title"].as_str().unwrap_or(&plugin_name).to_string();

        let scripts_entry = doc["scripts"]["entry"]
            .as_str()
            .unwrap_or("scripts/ae.ts")
            .to_string();

        let ae_plugins_dir = match doc["dev"]["ae_plugins_dir"].as_str() {
            Some("auto") | None => None,
            Some(path) => Some(dir.join(path)),
        };

        let cargo_text = std::fs::read_to_string(dir.join("Cargo.toml"))
            .map_err(|_| format!("no Cargo.toml in {}", dir.display()))?;
        let cargo: toml::Value =
            toml::from_str(&cargo_text).map_err(|e| format!("Cargo.toml: {e}"))?;
        let crate_name = cargo["package"]["name"]
            .as_str()
            .ok_or("Cargo.toml: missing [package] name")?
            .to_string();

        Ok(ProjectConfig {
            dir,
            plugin_name,
            match_name,
            id,
            version,
            panel_title,
            scripts_entry,
            ae_plugins_dir,
            crate_name,
        })
    }

    /// `target/<profile>/lib<crate>.dylib` — the cdylib cargo produces.
    pub fn cdylib_path(&self, profile: &str) -> PathBuf {
        self.dir
            .join("target")
            .join(profile)
            .join(format!("lib{}.dylib", self.crate_name.replace('-', "_")))
    }
}
