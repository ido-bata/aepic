//! `aepic package`: assemble a built cdylib into a signed `.bundle`
//! plugin and optionally link it into the user-level AE plug-in dir.
//!
//! Spike A path; the full `aepic build` orchestration lands with the
//! template work (docs/specs/template-and-cli.md).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use aepic_build::bundle::{self, BundleSpec};
use aepic_build::pipl::PiplSpec;

const USAGE: &str = "\
Usage: aepic package --bin <cdylib> --name <display name> [options]

Options:
  --bin <path>     Mach-O bundle produced by
                   `cargo build -p aepic-panel --features plugin-bundle`
                   (the feature links `ld -bundle`; a plain dylib is
                   rejected by AE's plugin loader)
  --name <name>    Plugin display name (PiPL name / Window menu entry)
  --out <dir>      Output directory (default: dist)
  --install        Symlink the bundle into the user AE plug-in directory
  --plugins-dir <dir>  Override the AE plug-in directory for --install
";

pub fn run(args: &[String]) -> ExitCode {
    let mut bin: Option<PathBuf> = None;
    let mut name: Option<String> = None;
    let mut out = PathBuf::from("dist");
    let mut install = false;
    let mut plugins_dir: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--bin" => {
                i += 1;
                bin = args.get(i).map(PathBuf::from);
            }
            "--name" => {
                i += 1;
                name = args.get(i).cloned();
            }
            "--out" => {
                i += 1;
                out = args.get(i).map(PathBuf::from).unwrap_or(out);
            }
            "--install" => install = true,
            "--plugins-dir" => {
                i += 1;
                plugins_dir = args.get(i).map(PathBuf::from);
            }
            "-h" | "--help" | "help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("error: unknown option '{other}'\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let (Some(bin), Some(name)) = (bin, name) else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    if !bin.is_file() {
        eprintln!("error: --bin '{}' does not exist", bin.display());
        return ExitCode::FAILURE;
    }

    let bundle_spec = BundleSpec::new(&name);
    // AE 2027 discovers AEGP plugins through `PluginDataEntryFunction3`
    // exports and invokes the PiPL entry point by the name shipping AEGP
    // plugins use (e.g. MochaAEAEGP's `AEGPEntryPointFunc`); a bare
    // `EntryPointFunc` PiPL alone did not load on AE 2027. The panel crate
    // exports both names.
    let pipl_spec = PiplSpec {
        name: name.clone(),
        entry_point: "AEGPEntryPointFunc".to_string(),
        ..Default::default()
    };

    match bundle::assemble(&bundle_spec, &pipl_spec, &bin, Path::new(&out)) {
        Ok(bundle_path) => {
            println!("assembled {}", bundle_path.display());
            if install {
                let dir = plugins_dir
                    .or_else(bundle::default_plugins_dir)
                    .expect("no home directory for default plug-in path");
                match bundle::install(&bundle_path, &dir) {
                    Ok(link) => println!("installed {}", link.display()),
                    Err(e) => {
                        eprintln!("error: install failed: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
