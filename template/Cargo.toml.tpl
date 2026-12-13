[package]
name = "{{CRATE_NAME}}"
version = "0.1.0"
edition = "2021"
license = "MIT OR Apache-2.0"
description = "{{PLUGIN_NAME}} — aepic After Effects panel plugin"

[lib]
# rlib enables `cargo test`; the plugin artifact is the cdylib.
crate-type = ["cdylib", "rlib"]

[features]
# Links the cdylib as a Mach-O bundle for AE (`ld -bundle`).
plugin-bundle = []
# Non-intrusive E2E file protocol; never ship this in a release build.
e2e = ["plugin-bundle", "aepic-panel/e2e"]

[dependencies]
# Framework crates resolve from the public repo at the release tag that
# matches the CLI version that scaffolded this project (`aepic --version`).
aepic-core = { git = "https://github.com/ido-bata/aepic", tag = "{{AEPIC_TAG}}" }
aepic-panel = { git = "https://github.com/ido-bata/aepic", tag = "{{AEPIC_TAG}}" }
aepic-sys = { git = "https://github.com/ido-bata/aepic", tag = "{{AEPIC_TAG}}" }
cpui = "0.1.0"
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[target.'cfg(target_os = "macos")'.dependencies]
objc2 = "0.6.5"
objc2-app-kit = "0.3.2"

[build-dependencies]
aepic-build = { git = "https://github.com/ido-bata/aepic", tag = "{{AEPIC_TAG}}" }

# Standalone project: never absorb into a parent cargo workspace.
[workspace]
