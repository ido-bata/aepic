fn main() {
    // `plugin-bundle` links this cdylib as a Mach-O bundle (`ld -bundle`);
    // AE's loader rejects plain dylibs. Link args from a dependency's
    // build script do not reach this crate, so the flag lives here.
    if std::env::var_os("CARGO_FEATURE_PLUGIN_BUNDLE").is_some() {
        #[cfg(target_os = "macos")]
        println!("cargo:rustc-link-arg=-Wl,-bundle");
    }

    // `aepic.toml` is the single configuration source: validate it, then
    // emit `src/generated/config.rs` so plugin identity, the AEGP match
    // name, and panel defaults compiled into the binary always match the
    // file `aepic build` reads for bundling.
    let cfg = match aepic_build::project::load(std::path::Path::new(".")) {
        Ok(cfg) => cfg,
        Err(e) => panic!("invalid aepic.toml: {e}"),
    };
    if let Err(e) = aepic_build::project::write_config(std::path::Path::new("."), &cfg) {
        panic!("aepic config codegen failed: {e}");
    }

    // TypeScript bridge: typecheck, ES3-bundle, and generate
    // `src/generated/scripts.rs` before the crate compiles. Fails the
    // build loudly (usually: `bun install` / `npm install` not run yet).
    if let Err(e) =
        aepic_build::scripts::generate(std::path::Path::new("."), &cfg.scripts_entry)
    {
        panic!("aepic scripts pipeline failed: {e}\n(hint: install node deps first: bun install)");
    }
    println!("cargo:rerun-if-changed=aepic.toml");
    println!("cargo:rerun-if-changed=scripts");
    println!("cargo:rerun-if-changed=build.rs");
}
