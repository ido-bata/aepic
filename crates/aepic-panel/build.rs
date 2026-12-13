// Build script for aepic-panel.
//
// Building with `--features plugin-bundle` links the cdylib as a Mach-O
// bundle (`ld -bundle`, filetype `MH_BUNDLE`): a bundle carries no
// `LC_ID_DYLIB` install name — its identity is the path dlopen opened — and
// After Effects' loader rejects plugins whose Mach-O says dylib. The flag
// must stay off for ordinary builds because `cargo:rustc-link-arg` also
// reaches the test binaries, which have to remain executables; the
// packaging pipeline (`aepic build` / `aepic package`) is the only place
// that turns the feature on.
fn main() {
    if std::env::var_os("CARGO_FEATURE_PLUGIN_BUNDLE").is_some() {
        #[cfg(target_os = "macos")]
        println!("cargo:rustc-link-arg=-Wl,-bundle");
    }
}
