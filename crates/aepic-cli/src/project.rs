//! `aepic.toml` loading — the project's durable config (spec §5.2).
//!
//! Parsing and validation live in [`aepic_build::project`] so the CLI and
//! the generated plugin's `build.rs` (which emits `src/generated/
//! config.rs`) read the exact same contract. This wrapper adds the
//! Cargo.toml-derived fields the CLI needs.

use std::path::{Path, PathBuf};

use aepic_build::project;

#[derive(Debug, Clone)]
#[allow(dead_code)] // fields consumed by the plugin build.rs / later CLI surfaces
pub struct ProjectConfig {
    pub dir: PathBuf,
    pub plugin_name: String,
    pub match_name: String,
    pub id: String,
    pub version: String,
    pub panel_title: String,
    pub scripts_entry: String,
    /// `dev.ae_plugins_dir`: "auto" or an explicit path (resolved against
    /// the project dir).
    pub ae_plugins_dir: Option<PathBuf>,
    /// `[package] name` from Cargo.toml (cdylib file stem).
    pub crate_name: String,
}

impl ProjectConfig {
    /// Loads `aepic.toml` + `Cargo.toml` from `dir` (defaults to cwd).
    pub fn load(dir: &Path) -> Result<Self, String> {
        let file = project::load(dir)?;
        let dir = dir
            .canonicalize()
            .map_err(|e| format!("project dir: {e}"))?;

        let cargo_text = std::fs::read_to_string(dir.join("Cargo.toml"))
            .map_err(|_| format!("no Cargo.toml in {}", dir.display()))?;
        let cargo: toml::Value =
            toml::from_str(&cargo_text).map_err(|e| format!("Cargo.toml: {e}"))?;
        let crate_name = cargo["package"]["name"]
            .as_str()
            .ok_or("Cargo.toml: missing [package] name")?
            .to_string();

        let ae_plugins_dir = file.ae_plugins_dir.map(|p| {
            let path = PathBuf::from(p);
            if path.is_absolute() {
                path
            } else {
                dir.join(path)
            }
        });

        Ok(ProjectConfig {
            dir,
            plugin_name: file.plugin_name,
            match_name: file.match_name,
            id: file.id,
            version: file.version,
            panel_title: file.panel_title,
            scripts_entry: file.scripts_entry,
            ae_plugins_dir,
            crate_name,
        })
    }

    /// Directory cargo writes build artifacts into: `$CARGO_TARGET_DIR`
    /// when set (relative paths resolve against the project dir, which is
    /// the workspace root for scaffolded projects), else `target/`.
    pub fn target_dir(&self) -> PathBuf {
        match std::env::var_os("CARGO_TARGET_DIR") {
            Some(dir) => {
                let dir = PathBuf::from(dir);
                if dir.is_absolute() {
                    dir
                } else {
                    self.dir.join(dir)
                }
            }
            None => self.dir.join("target"),
        }
    }

    /// `<target>/<profile>/lib<crate>.dylib` — the cdylib cargo produces.
    pub fn cdylib_path(&self, profile: &str) -> PathBuf {
        self.target_dir()
            .join(profile)
            .join(format!("lib{}.dylib", self.crate_name.replace('-', "_")))
    }
}
