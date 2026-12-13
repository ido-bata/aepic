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

/// Escapes the five XML-special characters for plist string content.
/// `check_display_name` permits `&`/`<`/`>` in plugin names, so values
/// must be escaped here or the emitted plist is malformed.
fn xml_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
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
        exe = xml_escape(&spec.executable_name),
        id = xml_escape(&spec.id),
        name = xml_escape(&spec.display_name),
        ver = xml_escape(&spec.version),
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

/// Copy `bundle` into `plugins_dir` so After Effects discovers it.
///
/// AE 2027 silently ignores symlinked bundles (verified on real host,
/// Issue #1), so installation is a real directory copy. An existing
/// destination of the same name — file, symlink, or directory — is
/// replaced.
pub fn install(bundle: &Path, plugins_dir: &Path) -> Result<PathBuf, BundleError> {
    fs::create_dir_all(plugins_dir)?;
    let name = bundle.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "bundle path has no file name")
    })?;
    let dest = plugins_dir.join(name);
    if let Ok(meta) = dest.symlink_metadata() {
        if meta.is_dir() && !meta.file_type().is_symlink() {
            fs::remove_dir_all(&dest)?;
        } else {
            fs::remove_file(&dest)?;
        }
    }
    copy_dir_all(bundle, &dest)?;
    Ok(dest)
}

fn copy_dir_all(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&entry.path(), &to)?;
        } else {
            // `fs::copy` follows symlinks, which is what we want for any
            // link inside the bundle; permissions are preserved.
            fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

/// Byte strings that must never appear in a release (non-`e2e`) plugin
/// binary: the file-protocol trigger path and its env override are
/// compiled out by `cfg(feature = "e2e")`, so their presence means the
/// test boundary leaked into a distributable artifact.
const E2E_MARKERS: &[&str] = &["aepic-e2e", "AE_E2E_TRIGGER"];

/// Verifies a built executable contains no e2e test-boundary surface.
/// Callers building release artifacts run this on the cdylib before
/// assembly so a misconfigured feature set fails the build instead of
/// shipping the protocol to users.
pub fn check_release_boundary(binary: &Path) -> Result<(), String> {
    let bytes = fs::read(binary).map_err(|e| format!("cannot read {}: {e}", binary.display()))?;
    for marker in E2E_MARKERS {
        if bytes.windows(marker.len()).any(|w| w == marker.as_bytes()) {
            return Err(format!(
                "release artifact {} contains e2e marker `{marker}` — \
                 build without the `e2e` feature for distribution",
                binary.display()
            ));
        }
    }
    Ok(())
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("aepic-bundle-test-{}-{}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn install_copies_real_directory() {
        let root = temp_dir("install");
        let src = root.join("src").join("Demo.bundle");
        fs::create_dir_all(src.join("Contents/MacOS")).unwrap();
        fs::write(src.join("Contents/Info.plist"), "plist").unwrap();
        fs::write(src.join("Contents/MacOS/demo"), "macho").unwrap();

        let plugins = root.join("plugins");
        let dest = install(&src, &plugins).unwrap();
        assert_eq!(dest, plugins.join("Demo.bundle"));
        assert!(dest.is_dir());
        assert!(!dest.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(
            fs::read_to_string(dest.join("Contents/Info.plist")).unwrap(),
            "plist"
        );
        assert_eq!(
            fs::read_to_string(dest.join("Contents/MacOS/demo")).unwrap(),
            "macho"
        );

        // Re-installing over the copy replaces it.
        fs::write(src.join("Contents/Info.plist"), "plist-v2").unwrap();
        install(&src, &plugins).unwrap();
        assert_eq!(
            fs::read_to_string(dest.join("Contents/Info.plist")).unwrap(),
            "plist-v2"
        );

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn info_plist_escapes_xml_specials() {
        let spec = BundleSpec {
            display_name: "A&B <Tools>".to_string(),
            id: "com.example.a-b".to_string(),
            version: "0.1.0".to_string(),
            ..BundleSpec::new("x")
        };
        let plist = info_plist(&spec);
        assert!(plist.contains("<string>A&amp;B &lt;Tools&gt;</string>"));
        assert!(!plist.contains("A&B"));
        // Every raw `&` must start a valid entity — no stray ampersands.
        let mut rest = plist.as_str();
        while let Some(pos) = rest.find('&') {
            let entity = &rest[pos..];
            assert!(
                entity.starts_with("&amp;")
                    || entity.starts_with("&lt;")
                    || entity.starts_with("&gt;")
                    || entity.starts_with("&quot;")
                    || entity.starts_with("&apos;"),
                "bare ampersand in plist: {entity}"
            );
            rest = &entity[1..];
        }
    }

    #[test]
    fn release_boundary_rejects_e2e_markers() {
        let root = temp_dir("boundary");
        let clean = root.join("clean.dylib");
        fs::write(&clean, b"macho bytes without markers").unwrap();
        assert!(check_release_boundary(&clean).is_ok());

        for marker in E2E_MARKERS {
            let dirty = root.join(format!("dirty-{}.dylib", marker));
            let mut bytes = b"macho ".to_vec();
            bytes.extend_from_slice(marker.as_bytes());
            fs::write(&dirty, &bytes).unwrap();
            let err = check_release_boundary(&dirty).unwrap_err();
            assert!(err.contains(marker), "{err}");
        }

        assert!(check_release_boundary(&root.join("missing.dylib")).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
