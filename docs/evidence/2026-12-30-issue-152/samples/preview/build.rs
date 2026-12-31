// Generated plugin build script — boilerplate owned by aepic-build.
// All pipeline logic (config codegen, TS bridge, link args) lives in
// `aepic_build::plugin::emit`; do not add build internals here.
//
// This example additionally supports toolchain-less checkouts (lint,
// docs review): when `node_modules` is absent, the `src/generated/`
// snapshot committed with the example is reused instead of running the
// pipeline. Run `bun install` to restore the full pipeline, and commit
// the regenerated `src/generated/` after editing `scripts/`.
fn main() {
    let toolchain = std::path::Path::new("node_modules/.bin/tsc").is_file();
    if !toolchain && std::path::Path::new("src/generated/scripts.rs").is_file() {
        // The snapshot is only reusable while it matches its sources:
        // recompute the pipeline-input fingerprint and refuse to build
        // against a stale `src/generated/`.
        let expected = aepic_build::plugin::inputs_fingerprint(std::path::Path::new("."))
            .unwrap_or_else(|e| panic!("aepic: cannot fingerprint inputs: {e}"));
        let recorded = std::fs::read_to_string("src/generated/fingerprint.txt")
            .unwrap_or_default();
        if recorded.trim() != expected {
            panic!(
                "aepic: src/generated snapshot is stale \
                 (scripts/ or aepic.toml changed since it was generated); \
                 run `bun install` to regenerate"
            );
        }
        #[cfg(target_os = "macos")]
        if std::env::var_os("CARGO_FEATURE_PLUGIN_BUNDLE").is_some() {
            println!("cargo:rustc-link-arg=-Wl,-bundle");
        }
        println!(
            "cargo:warning=aepic: node_modules not found; \
             reusing committed src/generated snapshot \
             (run `bun install` to regenerate)"
        );
        println!("cargo:rerun-if-changed=aepic.toml");
        println!("cargo:rerun-if-changed=scripts");
        println!("cargo:rerun-if-changed=build.rs");
        return;
    }
    match aepic_build::plugin::emit(std::path::Path::new(".")) {
        Ok(lines) => {
            for line in &lines {
                println!("{line}");
            }
        }
        Err(e) => panic!("{e}"),
    }
}
