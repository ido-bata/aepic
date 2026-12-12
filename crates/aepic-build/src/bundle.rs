//! macOS plugin-bundle assembly, ad-hoc signing, and installation.
//!
//! AEGP plugins are `.bundle` packages on macOS (the shape of every
//! shipping AEGP, e.g. the SDK Panelator and MochaAEAEGP); AE 2026/2027
//! loaders do not recognize a `.plugin`-suffixed AEGP bundle
//! ("No loaders recognized this plugin" in Plugin Loading.log). The
//! Mach-O itself is linked by `aepic-panel`'s build script with
//! `-Wl,-bundle`, so the assembled file is already a valid bundle and
//! only needs copying, resources, and a signature.
//!
//! Layout (verified against shipping Adobe plugins):
//!
//! ```text
//! <Name>.bundle/
//!   Contents/
//!     Info.plist
//!     PkgInfo                  # "AEgxFXTC"
//!     MacOS/<executable>        # Mach-O bundle produced by cargo
//!     Resources/<executable>.rsrc
//!     _CodeSignature/           # written by `codesign`
//! ```

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::pipl::{self, PiplSpec};

#[derive(Debug, Clone)]
pub struct BundleSpec {
    /// Bundle directory name, e.g. `Aepic Spike A.bundle`.
    pub bundle_name: String,
    /// Executable file name inside `Contents/MacOS/`.
    pub executable_name: String,
    /// `CFBundleIdentifier`, e.g. `com.aepic.spike-a`.
    pub id: String,
    /// `CFBundleName` / display name; also feeds the PiPL `name` property.
    pub display_name: String,
    /// `CFBundleVersion` / `CFBundleShortVersionString`.
    pub version: String,
}

impl BundleSpec {
    pub fn new(display_name: &str) -> Self {
        let ident = display_name
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>();
        Self {
            bundle_name: format!("{display_name}.bundle"),
            executable_name: "aepic_panel".to_string(),
            id: format!("com.aepic.{ident}"),
            display_name: display_name.to_string(),
            version: "0.1.0".to_string(),
        }
    }
}

#[derive(Debug)]
pub enum BundleError {
    Io(io::Error),
    Pipl(pipl::PiplError),
    Codesign {
        status: std::process::ExitStatus,
        stderr: String,
    },
}

impl std::fmt::Display for BundleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "bundle I/O error: {e}"),
            Self::Pipl(e) => write!(f, "PiPL error: {e}"),
            Self::Codesign { status, stderr } => {
                write!(f, "codesign failed ({status}): {stderr}")
            }
        }
    }
}

impl std::error::Error for BundleError {}

impl From<io::Error> for BundleError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<pipl::PiplError> for BundleError {
    fn from(e: pipl::PiplError) -> Self {
        Self::Pipl(e)
    }
}

/// Assemble `binary` into `<out_dir>/<bundle_name>` and ad-hoc sign it.
/// Returns the bundle path.
pub fn assemble(
    spec: &BundleSpec,
    pipl_spec: &PiplSpec,
    binary: &Path,
    out_dir: &Path,
) -> Result<PathBuf, BundleError> {
    let bundle = out_dir.join(&spec.bundle_name);
    let contents = bundle.join("Contents");
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::create_dir_all(contents.join("Resources"))?;

    let exe_path = contents.join("MacOS").join(&spec.executable_name);
    fs::copy(binary, &exe_path)?;

    let rsrc = pipl::generate_rsrc(pipl_spec)?;
    fs::write(
        contents
            .join("Resources")
            .join(format!("{}.rsrc", spec.executable_name)),
        rsrc,
    )?;

    fs::write(contents.join("PkgInfo"), b"AEgxFXTC")?;
    fs::write(contents.join("Info.plist"), info_plist(spec))?;

    sign_adhoc(&bundle)?;
    Ok(bundle)
}

fn info_plist(spec: &BundleSpec) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>CFBundleDevelopmentRegion</key>\n\t<string>English</string>\n\
         \t<key>CFBundleExecutable</key>\n\t<string>{exe}</string>\n\
         \t<key>CFBundleIdentifier</key>\n\t<string>{id}</string>\n\
         \t<key>CFBundleInfoDictionaryVersion</key>\n\t<string>6.0</string>\n\
         \t<key>CFBundleName</key>\n\t<string>{name}</string>\n\
         \t<key>CFBundlePackageType</key>\n\t<string>AEgx</string>\n\
         \t<key>CFBundleSignature</key>\n\t<string>FXTC</string>\n\
         \t<key>CFBundleShortVersionString</key>\n\t<string>{ver}</string>\n\
         \t<key>CFBundleVersion</key>\n\t<string>{ver}</string>\n\
         \t<key>CFBundleSupportedPlatforms</key>\n\
         \t<array>\n\t\t<string>MacOSX</string>\n\t</array>\n\
         </dict>\n</plist>\n",
        exe = spec.executable_name,
        id = spec.id,
        name = spec.display_name,
        ver = spec.version,
    )
}

fn sign_adhoc(bundle: &Path) -> Result<(), BundleError> {
    let out = Command::new("codesign")
        .args(["--force", "--sign", "-", "--timestamp=none"])
        .arg(bundle)
        .output()?;
    if !out.status.success() {
        return Err(BundleError::Codesign {
            status: out.status,
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    Ok(())
}

/// Default user-level AE plug-in directory (no sudo required).
pub fn default_plugins_dir() -> Option<PathBuf> {
    dirs_home().map(|h| h.join("Library/Application Support/Adobe/Common/Plug-ins/7.0/MediaCore"))
}

/// Symlink `bundle` into `plugins_dir` so After Effects discovers it.
/// Replaces an existing link of the same name. The link target is always
/// absolute so the link survives cwd changes.
pub fn install(bundle: &Path, plugins_dir: &Path) -> Result<PathBuf, BundleError> {
    fs::create_dir_all(plugins_dir)?;
    let target = fs::canonicalize(bundle)?;
    let link = plugins_dir.join(target.file_name().unwrap());
    if link.symlink_metadata().is_ok() {
        fs::remove_file(&link)?;
    }
    std::os::unix::fs::symlink(&target, &link)?;
    Ok(link)
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}
