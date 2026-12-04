// Build script for aepic-sys.
//
// Two binding sources, one output contract:
//   * AE SDK present  -> bindgen over the real SDK headers (wrapper.h).
//   * AE SDK absent   -> bindgen over shim.h, a committed minimal C header
//                        declaring only the FFI surface aepic-core consumes.
//                        This keeps SDK-less environments (CI, contributors)
//                        able to `cargo build --workspace`; the shim is never
//                        loaded into After Effects because no .plugin can be
//                        produced without the SDK.
//
// SDK resolution mirrors ADR-0003 and shares src/sdk_resolve.rs with the
// library and `aepic doctor`.

use std::env;
use std::path::PathBuf;

#[allow(dead_code)]
mod sdk {
    include!("src/sdk_resolve.rs");
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    let sdk_root = sdk::resolve().map(|loc| {
        eprintln!(
            "aepic-sys: AE SDK resolved from {:?} ({:?})",
            loc.root, loc.source
        );
        loc.root
    });

    let (header, clang_args): (PathBuf, Vec<String>) = match &sdk_root {
        Some(root) => {
            let headers = root.join("Headers");
            let mut args = vec![
                // Shadow <Cocoa/Cocoa.h> before system paths: the SDK only
                // needs the NSView typedef, and the real umbrella would make
                // bindgen parse all of AppKit.
                format!("-I{}", manifest.join("cocoa_stub").display()),
                format!("-I{}", headers.display()),
                format!("-I{}", headers.join("SP").display()),
                "-x".to_string(),
                "c++".to_string(),
            ];
            // macOS SDK for system frameworks (CoreFoundation, Cocoa, ...).
            if let Ok(sdk_path) = std::process::Command::new("xcrun")
                .args(["--show-sdk-path"])
                .output()
            {
                if sdk_path.status.success() {
                    let sdk_path = String::from_utf8_lossy(&sdk_path.stdout).trim().to_string();
                    if !sdk_path.is_empty() {
                        args.push("-isysroot".to_string());
                        args.push(sdk_path.clone());
                        args.push(format!("-F{}/System/Library/Frameworks", sdk_path));
                    }
                }
            }
            (manifest.join("wrapper.h"), args)
        }
        None => {
            eprintln!(
                "aepic-sys: AE SDK not found; generating bindings from shim.h \
                 (SDK-dependent builds will not link into After Effects)"
            );
            (manifest.join("shim.h"), Vec::new())
        }
    };

    // Re-run when SDK inputs or our headers change.
    println!("cargo:rerun-if-changed={}", header.display());
    println!("cargo:rerun-if-env-changed=AESDK_ROOT");
    if let Some(root) = &sdk_root {
        println!("cargo:rerun-if-changed={}/Headers", root.display());
    }

    let bindings = bindgen::Builder::default()
        .header(header.to_str().expect("header path is utf-8"))
        .clang_args(&clang_args)
        .layout_tests(false)
        .derive_debug(true)
        .generate()
        .expect("bindgen failed to generate AE SDK bindings");

    bindings
        .write_to_file(out_dir.join("bindings.rs"))
        .expect("failed to write bindings.rs");

    // Lets the library (and tests) report which binding source was used.
    println!("cargo::rustc-check-cfg=cfg(aepic_sdk_present)");
    if sdk_root.is_some() {
        println!("cargo:rustc-cfg=aepic_sdk_present");
    }
}
